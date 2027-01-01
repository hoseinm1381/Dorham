import type { NoiseRemoval } from './strong-denoiser';
import type { Share } from '@dorham/contracts';
import type { MediaTransport, MediaOptions } from './index';
import { browserAudioProcessing, type AudioProcessing } from './audio-processing';
import type { ScreenQuality } from './screen-quality';

type DirectAudio = Pick<MediaTransport, 'setDevice' | 'setOutputDevice' | 'setAudioProcessing'
  | 'getAudioProcessing' | 'getNoiseRemoval' | 'getLocalAudioStream'> & {
  isActive(): boolean;
  setTesting(value: boolean): Promise<void>;
};

// Public chat never needs to parse or instantiate the RTC SDK. One adapter is
// loaded on the first explicit voice join, and stale loads are disposed safely.
export class DeferredTransport implements MediaTransport {
  private inner: MediaTransport | null = null; private loading: Promise<MediaTransport> | null = null;
  private muted = false; private deafened = false; private generation = 0; private destroyed = false;
  private audioTests = 0; private audioStateTask: Promise<void> = Promise.resolve();
  private syncAudioState() {
    const task = this.audioStateTask.catch(() => {}).then(async () => {
      if (this.destroyed) return;
      await this.direct?.setTesting(this.audioTests > 0);
      await this.inner?.setMuted(this.audioTests > 0 || this.muted);
      await this.inner?.setDeafened(this.audioTests > 0 || this.deafened);
    }); this.audioStateTask = task; return task;
  }
  async beginAudioTest() {
    this.audioTests++; window.dispatchEvent(new CustomEvent('dorham-audio-test', { detail: true }));
    let released = false;
    const release = async () => { if (released) return; released = true; this.audioTests--; window.dispatchEvent(new CustomEvent('dorham-audio-test', { detail: this.audioTests > 0 })); await this.syncAudioState(); };
    try { await this.syncAudioState(); return release; } catch (error) { await release().catch(() => {}); throw error; }
  }
  constructor(private mode: 'mesh' | 'livekit' | 'native', private options: MediaOptions, private direct?: DirectAudio) {}
  private get audio() { return this.direct?.isActive() ? this.direct : this.inner; }
  get room() { return this.inner?.room || null; }
  getCapabilities() { return this.inner?.getCapabilities() || { audio: typeof navigator.mediaDevices?.getUserMedia === 'function', screenCapture: typeof navigator.mediaDevices?.getDisplayMedia === 'function', nativeVideo: this.mode === 'native', amplification: true, microphoneGain: this.mode !== 'native', sharedAudio: this.mode === 'livekit' && (!(globalThis as any).desktop || Boolean((globalThis as any).desktop.systemAudioSafe)), outputSelection: typeof (AudioContext.prototype as any).setSinkId === 'function' }; }
  private load() {
    if (this.inner) return Promise.resolve(this.inner);
    if (!this.loading) { const epoch = this.generation;
      this.loading = (async () => {
        const inner: MediaTransport = this.mode === 'livekit' ? new (await import('./livekit')).LiveKitTransport(this.options) : this.mode === 'native' ? new (await import('./native')).NativeTransport(this.options) : new (await import('./mesh')).MeshTransport(this.options);
        if (this.destroyed || epoch !== this.generation) { await inner.destroy(); throw new Error('Voice connection was cancelled.'); }
        this.inner = inner;
        await inner.setMuted(this.audioTests > 0 || this.muted); await inner.setDeafened(this.audioTests > 0 || this.deafened); return inner;
      })().finally(() => { this.loading = null; });
    }
    return this.loading;
  }
  async join(channelId: string, transferEpoch?: string) { const epoch = this.generation, inner = await this.load(); if (epoch !== this.generation || this.destroyed) return; await inner.join(channelId, transferEpoch); }
  async leave() { this.generation++; await this.inner?.leave(); }
  async destroy() { this.destroyed = true; this.generation++; await this.inner?.destroy(); this.inner = null; }
  async reconnect() { await this.inner?.reconnect(); }
  async setMuted(value: boolean) { this.muted = value; if (!this.destroyed) await this.inner?.setMuted(this.audioTests > 0 || this.muted); }
  async setDeafened(value: boolean) { this.deafened = value; if (value) void this.inner?.setDeafened(true).catch(() => {}); await this.syncAudioState(); }
  setVolume(user: string, value: number) { this.inner?.setVolume(user, value); }
  setStreamVolume(lease: string, value: number) { this.inner?.setStreamVolume?.(lease, value); }
  async setDevice(value: string) { await this.audio?.setDevice(value); }
  async setOutputDevice(value: string) { await this.audio?.setOutputDevice?.(value); }
  getLocalAudioStream() { return this.audio?.getLocalAudioStream?.() || null; }
  getAudioProcessing() { return this.audio?.getAudioProcessing?.() || browserAudioProcessing(this.options.audioProcessing || { noiseSuppression: true, echoCancellation: true, autoGainControl: true }); }
  getNoiseRemoval() { return this.audio?.getNoiseRemoval?.() ?? { requested: this.options.noiseRemoval ?? 'standard', active: 'standard' as const, status: 'inactive' as const }; }
  async setNoiseRemoval(mode: NoiseRemoval) { this.options.noiseRemoval = mode; await this.inner?.setNoiseRemoval?.(mode); }
  async setVoiceClarity(enabled: boolean) { this.options.voiceClarity = enabled; await this.inner?.setVoiceClarity?.(enabled); }
  async setBoostNoise(value: { enabled: boolean; threshold: number; activationDb?: number }) { this.options.boostNoise = value; await this.inner?.setBoostNoise?.(value); }
  async setMicrophoneGain(value: number) { this.options.microphoneGain = value; await this.inner?.setMicrophoneGain?.(value); }
  async setAudioProcessing(value: AudioProcessing) {
    if (this.direct?.isActive()) await this.direct.setAudioProcessing?.(value);
    await this.inner?.setAudioProcessing?.(value);
    this.options.audioProcessing = { ...value };
  }
  async startShare(quality?: ScreenQuality, options?: { includeAudio?: boolean; bandwidth?: number }) { if (!this.inner?.room) throw new Error('Join a voice channel first.'); await this.inner.startShare(quality, options); }
  async setShareQuality(quality: ScreenQuality, bandwidth?:number) { await this.inner?.setShareQuality(quality,bandwidth); }
  async stopShare() { await this.inner?.stopShare(); }
  get stopShareAudio() { return this.inner?.stopShareAudio?.bind(this.inner); }
  get switchShareSource() { return this.inner?.switchShareSource?.bind(this.inner); }
  async getConnectionQuality() { return this.inner?.getConnectionQuality?.(); }
  async subscribe(share: Share, enabled: boolean) { await this.inner?.subscribe(share, enabled); }
  async getStats() { return await this.inner?.getStats() || {}; }
}
