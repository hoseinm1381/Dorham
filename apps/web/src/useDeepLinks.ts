import { useEffect, useState, type Dispatch, type RefObject, type SetStateAction } from 'react';
import { consumeAndroidLink } from './AndroidNotifications';
import { dismissAndroidShare, pendingAndroidShare, request, serverUrl, type AndroidShare } from './api';
import type { Snapshot } from './app-types';
import { t as tr } from './i18n';
import { takeInviteLanding } from './RecoverySetup';

/**
 * Coordinates invite URLs, conversation/channel deep links, Android share
 * intents, and Android hardware back-button dismissal.
 */
export function useDeepLinks({
  android,
  authReady,
  userId,
  refresh,
  snapshotRef,
  setIncomingShare,
  setServerId,
  setConversationId,
  setMobileNav,
  onEnterInvitedServer,
  onNavigateChannel,
  onOpenMessage,
  onRun,
  onError,
  onClearReveal,
}: {
  android: boolean;
  authReady: boolean;
  userId: string | undefined;
  refresh: () => Promise<void>;
  snapshotRef: RefObject<Snapshot | null>;
  setIncomingShare: Dispatch<SetStateAction<AndroidShare | undefined>>;
  setServerId: Dispatch<SetStateAction<string | null>>;
  setConversationId: Dispatch<SetStateAction<string | null>>;
  setMobileNav: Dispatch<SetStateAction<boolean>>;
  onEnterInvitedServer: (result: { id: string; channelId?: string | null }, enterVoice?: boolean) => Promise<void>;
  onNavigateChannel: (target: { serverId: string; channelId: string }) => Promise<void>;
  onOpenMessage: (conversation: string, id: string) => void;
  onRun: (fn: () => Promise<unknown>) => Promise<void>;
  onError: (e: unknown) => void;
  onClearReveal: () => void;
}) {
  useEffect(() => {
    if (!android || !userId) {
      setIncomingShare(undefined);
      return;
    }
    let live = true;
    let revision = 0;
    let receivedId: string | undefined;
    const read = () => {
      const currentRev = ++revision;
      void pendingAndroidShare()
        .then(share => {
          if (live && currentRev === revision) {
            receivedId = share?.id;
            setIncomingShare(share);
          }
        })
        .catch(() => {
          if (!live || currentRev !== revision) return;
          setIncomingShare(undefined);
          onError(new Error(tr('Share up to four readable files and 4000 characters at a time.')));
        });
    };
    read();
    window.addEventListener('dorham-incoming-share', read);
    return () => {
      live = false;
      if (receivedId) dismissAndroidShare(receivedId);
      setIncomingShare(undefined);
      window.removeEventListener('dorham-incoming-share', read);
    };
  }, [android, userId]);

  useEffect(() => {
    if (!userId) return;
    const guestLanding = takeInviteLanding();
    const code = new URLSearchParams(location.search).get('invite');
    if (guestLanding) {
      void onRun(() =>
        onEnterInvitedServer({ id: guestLanding.serverId, channelId: guestLanding.channelId }),
      );
    } else if (code) {
      void onRun(async () => {
        const result = await request('/invites/join', { code });
        await onEnterInvitedServer(result);
        onClearReveal();
        window.history.replaceState(null, '', location.pathname);
      });
    }
  }, [userId]);

  useEffect(() => {
    if (!authReady || !userId) return;
    const url = new URL(location.href);
    const conversation = url.searchParams.get('conversation');
    const message = url.searchParams.get('message');
    if (conversation && message) {
      onOpenMessage(conversation, message);
      url.searchParams.delete('conversation');
      url.searchParams.delete('message');
      window.history.replaceState(null, '', url.pathname + url.search + url.hash);
    }
  }, [authReady, userId]);

  useEffect(() => {
    if (!userId) return;
    const params = new URLSearchParams(location.search);
    const server = params.get('server');
    const channel = params.get('channel');
    if (server && channel) {
      void onRun(() => onNavigateChannel({ serverId: server, channelId: channel }));
      window.history.replaceState(null, '', location.pathname);
    }
  }, [userId]);

  // The OS notification can arrive before bootstrap includes a new DM.
  const [pending, setPending] = useState<{ account: string; id: string }>();
  const snapshot = snapshotRef.current;
  useEffect(() => {
    if (!pending) return;
    if (pending.account !== userId) { setPending(undefined); return; }
    const channel = snapshot?.channels.find(item => item.conversationId === pending.id);
    if (channel || snapshot?.dms.some(item => item.id === pending.id)) {
      setServerId(channel?.serverId || null);
      setConversationId(pending.id);
      setMobileNav(false);
      setPending(undefined);
    }
  }, [pending, snapshot, userId]);

  useEffect(() => {
    if (!pending || pending.account !== userId) return;
    const timer = setTimeout(() => {
      setPending(undefined);
      onError(new Error(tr('That conversation is no longer available.')));
    }, 30000);
    return () => clearTimeout(timer);
  }, [pending, userId]);

  useEffect(() => {
    if (!android || !userId) return;
    const open = () => {
      void consumeAndroidLink()
        .then(async value => {
          if (!value || snapshotRef.current?.me.id !== userId) return;
          const url = new URL(value);
          if (url.origin !== serverUrl()) return;
          setPending(undefined);
          const conversation = url.searchParams.get('conversation');
          const server = url.searchParams.get('server');
          const channel = url.searchParams.get('channel');
          const invite = url.searchParams.get('invite');
          if (invite) {
            const result = await request('/invites/join', { code: invite });
            await onEnterInvitedServer(result);
          } else if (server && channel) {
            await onNavigateChannel({ serverId: server, channelId: channel });
          } else if (conversation && url.searchParams.get('message')) {
            onOpenMessage(conversation, url.searchParams.get('message')!);
          } else if (conversation) {
            const snap = snapshotRef.current;
            setPending({ account: userId, id: conversation });
            if (!snap?.dms.some(item => item.id === conversation) &&
                !snap?.channels.some(item => item.conversationId === conversation)) {
              await refresh();
            }
          }
        })
        .catch(onError);
    };
    open();
    window.addEventListener('dorham-open-link', open);
    return () => window.removeEventListener('dorham-open-link', open);
  }, [android, userId]);
}
