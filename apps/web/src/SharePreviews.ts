import { useEffect, useState, type RefObject } from 'react';
import type { Socket } from 'socket.io-client';
import type { VoiceRoom } from '@dorham/contracts';
import type { RemoteScreen } from '@dorham/media';
import { ack } from '../../../packages/media/src/signaling';

const emptyPreviews: Record<string, string> = {};
const previewKey = 'dorham-share-stills';

export function readShareStillPreference() {
  try { return localStorage.getItem(previewKey) !== 'false'; } catch { return true; }
}

export function saveShareStillPreference(enabled: boolean) {
  try { localStorage.setItem(previewKey, String(enabled)); } catch { /* The live control still works for this session. */ }
}

async function captureStill(track: MediaStreamTrack, signal: AbortSignal) {
  const video = document.createElement('video');
  video.muted = true;
  video.playsInline = true;
  try {
    await new Promise<void>((resolve, reject) => {
      video.addEventListener('loadeddata', () => resolve(), { once: true, signal });
      signal.addEventListener('abort', () => reject(signal.reason), { once: true });
      video.srcObject = new MediaStream([track]);
      void video.play().catch(reject);
    });
    signal.throwIfAborted();
    const scale = Math.min(1, 640 / video.videoWidth, 360 / video.videoHeight);
    const width = Math.max(1, Math.round(video.videoWidth * scale));
    const height = Math.max(1, Math.round(video.videoHeight * scale));
    // Discard fine detail before expanding the image. Only the softened version leaves the device.
    const tiny = document.createElement('canvas'), still = document.createElement('canvas');
    const down = Math.min(48 / width, 28 / height);
    tiny.width = Math.max(1, Math.round(width * down));
    tiny.height = Math.max(1, Math.round(height * down));
    still.width = width;
    still.height = height;
    const input = tiny.getContext('2d'), output = still.getContext('2d');
    if (!input || !output || !video.videoWidth || !video.videoHeight) return '';
    input.imageSmoothingQuality = 'high';
    input.drawImage(video, 0, 0, tiny.width, tiny.height);
    output.drawImage(tiny, 0, 0, width, height);
    return still.toDataURL('image/jpeg', 0.62).split(',')[1] || '';
  } finally {
    video.pause();
    video.srcObject = null;
  }
}

export function useSharePreviews(socket: RefObject<Socket | null>, connected: boolean, room: VoiceRoom | null, local: RemoteScreen | null, enabled: boolean) {
  const [images, setImages] = useState<Record<string, string>>(emptyPreviews);
  const channel = room?.channelId;
  const supported = room?.sharePreviews === true;
  const leasesKey = JSON.stringify(supported ? room.shares.map(share => share.id).sort() : []);
  const id = local?.leaseId;
  const track = local?.stream.getVideoTracks()[0];
  const native = Boolean(local?.native?.local);
  useEffect(() => {
    const connection = socket.current;
    if (!supported || !connected || !connection?.connected || !id) return;
    const cancel = new AbortController();
    const signal = AbortSignal.any
      ? AbortSignal.any([cancel.signal, AbortSignal.timeout(7000)])
      : cancel.signal;
    const timeout = setTimeout(() => cancel.abort(), 7000);
    // Clear first on a source switch or privacy change.
    void ack(connection, 'share:preview', { leaseId: id, image: '' }).then(async () => {
      if (!enabled || signal.aborted) return;
      const image = native
        ? (await (await import('../../../packages/media/src/native')).NativeMedia.captureSharePreview({ leaseId: id })).image
        : track ? await captureStill(track, signal) : '';
      if (typeof image === 'string' && image && !signal.aborted && connection.connected) {
        try { await ack(connection, 'share:preview', { leaseId: id, image }); }
        catch (error) {
          if ((error as { code?: string }).code !== 'RATE_LIMIT') return;
          await new Promise(resolve => setTimeout(resolve, 550));
          if (!signal.aborted && connection.connected) await ack(connection, 'share:preview', { leaseId: id, image });
        }
      }
    }).catch(() => {}).finally(() => clearTimeout(timeout));
    return () => { clearTimeout(timeout); cancel.abort(); };
  }, [socket, connected, supported, channel, id, track, native, enabled]);
  useEffect(() => {
    const connection = socket.current;
    setImages(emptyPreviews);
    if (!supported || !connected || !connection?.connected) return;
    const ids = new Set<string>(JSON.parse(leasesKey));
    const revision = new Map<string, number>();
    let active = true;
    const refresh = ({ leaseId }: { leaseId: string }) => {
      if (!ids.has(leaseId)) return;
      const request = (revision.get(leaseId) || 0) + 1;
      revision.set(leaseId, request);
      // A changed lease can be a privacy opt-out. Never keep displaying the old image on timeout.
      setImages(previous => previous[leaseId] ? { ...previous, [leaseId]: '' } : previous);
      void ack<{ image: string }>(connection, 'share:preview:get', { leaseId }).then(({ image }) => {
        if (!active || request !== revision.get(leaseId)) return;
        const valid = image && image.length <= 36 * 1024 && /^[A-Za-z0-9+/]+=*$/.test(image);
        setImages(previous => ({ ...previous, [leaseId]: valid ? `data:image/jpeg;base64,${image}` : '' }));
      }).catch(() => {});
    };
    connection.on('share:preview:changed', refresh);
    for (const leaseId of ids) refresh({ leaseId });
    return () => { active = false; connection.off('share:preview:changed', refresh); };
  }, [socket, connected, supported, channel, leasesKey]);
  return connected && supported ? images : emptyPreviews;
}
