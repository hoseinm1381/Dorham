// The SDK currently omits windowAudio when translating capture options.
// Use the browser API directly so a window request never silently becomes
// a request for all system sound when the user chooses a window.
export type ScreenCaptureSettings = { width: number; height: number; fps: number };
type Selection = { sourceName: string; audioScope: 'none' | 'application' | 'system'; includesDorhamAudio?: boolean };
export type NativeVideo = { stream: MediaStream; stop(): void; captureId?: number; setQuality?(settings: ScreenCaptureSettings): Promise<void>; selection: Selection & { surface: 'window' | 'monitor' } };
type CaptureAudio = { id: string; pcm?: Uint8Array; error?: string };
type DesktopCapture = { systemAudioSafe?: boolean; captureNativeVideo?(settings: ScreenCaptureSettings, audio: boolean, replacing?: boolean): Promise<NativeVideo>; chooseCompatibilitySource?(): Promise<{ sourceId: string } | null>; getCaptureSelection?(): Promise<Selection | null>; startCaptureAudio?(captureId?: number): Promise<Selection & { id: string }>; stopCaptureAudio?(id: string): void; acknowledgeCaptureAudio?(id: string): void; onCaptureAudio?(listener: (packet: CaptureAudio) => void): () => void };
let desktopSound: boolean | undefined;
let compatibilityVideo = false;
const desktop = () => (globalThis as typeof globalThis & { desktop?: DesktopCapture }).desktop;
export function setDesktopCaptureCapabilities(value: { sharedAudio: boolean; compatibilityVideo?: boolean }) { desktopSound = value.sharedAudio === true; compatibilityVideo = value.compatibilityVideo === true; }
export function sharedSoundSupported() { return !desktop() || (desktopSound ?? Boolean(desktop()?.systemAudioSafe)); }
const cleanups = new WeakMap<MediaStream, () => void>(), selections = new WeakMap<MediaStream, Selection & { surface?: string }>();
const audioCleanups = new WeakMap<MediaStream, () => void>();
const qualityUpdates = new WeakMap<MediaStream, NonNullable<NativeVideo['setQuality']>>();
const captureSources = new WeakMap<MediaStream, MediaStreamTrack>();
export async function updateCaptureQuality(stream: MediaStream | null, settings: ScreenCaptureSettings) {
  if (!stream) return;
  const native = qualityUpdates.get(stream);
  if (native) await native(settings);
  else await (captureSources.get(stream) ?? stream.getVideoTracks()[0])?.applyConstraints({
    width: { ideal: settings.width, max: settings.width },
    height: { ideal: settings.height, max: settings.height },
    frameRate: { ideal: settings.fps, max: settings.fps },
  });
}
export async function applyShareCaptureLimit(stream: MediaStream, requested: ScreenCaptureSettings, granted: ScreenCaptureSettings) {
  if (requested.width === granted.width && requested.height === granted.height && requested.fps === granted.fps) return;
  await updateCaptureQuality(stream, granted);
}

const minimumScreenEdge = 480;

// Narrow windows and ultrawide sources may have a short edge below the
// publishing floor even before WebRTC encodes them. Preserve their aspect ratio.
export function screenFrameFloor() {
  let canvas: OffscreenCanvas | undefined;
  return (frame: VideoFrame) => {
    const { displayWidth: width, displayHeight: height } = frame;
    if (Math.min(width, height) >= minimumScreenEdge) return frame;
    const [w, h] = width >= height ? [854, minimumScreenEdge] : [minimumScreenEdge, 854];
    canvas ??= new OffscreenCanvas(w, h);
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
    const context = canvas.getContext('2d', { alpha: false });
    if (!context) throw new Error('Screen capture could not maintain 480p.');
    const scale = Math.min(w / width, h / height);
    const fittedWidth = width * scale, fittedHeight = height * scale;
    context.fillStyle = '#000';
    context.fillRect(0, 0, w, h);
    context.drawImage(frame, (w - fittedWidth) / 2, (h - fittedHeight) / 2, fittedWidth, fittedHeight);
    return new VideoFrame(canvas, { timestamp: frame.timestamp, duration: frame.duration ?? undefined });
  };
}

function protectBrowserCapture(stream: MediaStream, source: MediaStreamTrack) {
  // Chromium exposes these constructors on the window. Other engines retain
  // their original capture track and use the sender's resolution preference.
  const { MediaStreamTrackProcessor: Processor, MediaStreamTrackGenerator: Generator } = globalThis as typeof globalThis & {
    MediaStreamTrackProcessor?: new (options: { track: MediaStreamTrack }) => { readable: ReadableStream<VideoFrame> };
    MediaStreamTrackGenerator?: new (options: { kind: 'video' }) => MediaStreamTrack & { writable: WritableStream<VideoFrame> };
  };
  if (!Processor || !Generator || typeof OffscreenCanvas !== 'function') return;
  const output = new Generator({ kind: 'video' });
  const reader = new Processor({ track: source }).readable.getReader();
  const writer = output.writable.getWriter();
  const floor = screenFrameFloor();
  stream.removeTrack(source);
  stream.addTrack(output);
  captureSources.set(stream, source);
  let stopped = false;
  const close = () => {
    if (stopped) return;
    stopped = true;
    source.stop();
    void reader.cancel().catch(() => {});
    void writer.abort().catch(() => {});
    output.stop();
  };
  source.addEventListener('ended', () => { close(); output.dispatchEvent(new Event('ended')); }, { once: true });
  void (async () => {
    while (!stopped) {
      const { value, done } = await reader.read();
      if (done) break;
      let frame = value;
      try {
        frame = floor(value);
        await writer.write(frame);
      } finally {
        value.close();
        if (frame !== value) frame.close();
      }
    }
  })().catch(() => {}).finally(() => {
    if (!stopped) { close(); output.dispatchEvent(new Event('ended')); }
    reader.releaseLock();
    writer.releaseLock();
  });
  return close;
}
export function stopScreenCapture(stream?: MediaStream | null) { if (!stream) return; cleanups.get(stream)?.(); cleanups.delete(stream); stream.getTracks().forEach(track => track.stop()); }
export function stopScreenAudio(stream: MediaStream) {
  audioCleanups.get(stream)?.();
  audioCleanups.delete(stream);
  for (const audio of stream.getAudioTracks()) { audio.stop(); stream.removeTrack(audio); }
  const selection = selections.get(stream);
  if (selection) selections.set(stream, { ...selection, audioScope: 'none', includesDorhamAudio: false });
}
async function captureCompatibilityScreen(choose: NonNullable<DesktopCapture['chooseCompatibilitySource']>, settings: ScreenCaptureSettings) {
  const selection = await choose();
  if (!selection) throw new DOMException('Screen sharing was cancelled.', 'NotAllowedError');
  const video = { mandatory: { chromeMediaSource: 'desktop', chromeMediaSourceId: selection.sourceId, maxWidth: settings.width, maxHeight: settings.height, maxFrameRate: settings.fps } };
  return navigator.mediaDevices.getUserMedia({ audio: false, video: video as MediaTrackConstraints });
}
export async function captureScreen(settings: ScreenCaptureSettings, includeAudio: boolean, replacing = false): Promise<MediaStream> {
  const options: DisplayMediaStreamOptions & { windowAudio: 'window' | 'exclude'; systemAudio: 'include' | 'exclude'; selfBrowserSurface: 'exclude' } = {
    video: { width: { ideal: settings.width, max: settings.width }, height: { ideal: settings.height, max: settings.height }, frameRate: { ideal: settings.fps, max: settings.fps } },
    audio: includeAudio ? { restrictOwnAudio: true, suppressLocalAudioPlayback: false, echoCancellation: false, noiseSuppression: false, autoGainControl: false } as MediaTrackConstraints : false,
    windowAudio: includeAudio ? 'window' : 'exclude',
    systemAudio: includeAudio ? 'include' : 'exclude',
    selfBrowserSurface: 'exclude',
  };
  const native = desktop();
  const nativeVideo = native?.captureNativeVideo ? await native.captureNativeVideo(settings, includeAudio, replacing) : undefined;
  const stream = nativeVideo?.stream ?? (compatibilityVideo && !includeAudio && native?.chooseCompatibilitySource
    ? await captureCompatibilityScreen(native.chooseCompatibilitySource, settings)
    : await navigator.mediaDevices.getDisplayMedia(options));
  const source = stream.getVideoTracks()[0];
  const stopBrowserCapture = !nativeVideo && source ? protectBrowserCapture(stream, source) : undefined;
  const video = stream.getVideoTracks()[0];
  if (video) video.contentHint = 'detail';
  if (!nativeVideo && !native?.getCaptureSelection) {
    if (stopBrowserCapture) cleanups.set(stream, stopBrowserCapture);
    return stream;
  }
  let context: AudioContext | undefined, node: AudioWorkletNode | undefined, remove: (() => void) | undefined, id: string | undefined, closed = false;
  const stopAudio = () => {
    remove?.(); remove = undefined;
    if (id) native?.stopCaptureAudio?.(id);
    id = undefined;
    node?.port.postMessage('destroy'); node?.port.close(); node?.disconnect(); node = undefined;
    void context?.close().catch(() => {}); context = undefined;
  };
  const close = () => { if (closed) return; closed = true; stopScreenAudio(stream); nativeVideo?.stop(); stopBrowserCapture?.(); };
  cleanups.set(stream, close);
  audioCleanups.set(stream, stopAudio);
  if (nativeVideo?.setQuality) qualityUpdates.set(stream, nativeVideo.setQuality);
  video?.addEventListener('ended', close, { once: true });
  try {
    const selection = nativeVideo?.selection ?? await native?.getCaptureSelection?.();
    if (selection) selections.set(stream, selection);
    if (!includeAudio || !selection || selection.audioScope === 'none') return stream;
    context = new AudioContext({ sampleRate: 48000 });
    await context.audioWorklet.addModule(new URL('audio/share-audio-worklet.js', document.baseURI).href);
    node = new AudioWorkletNode(context, 'dorham-share-audio', { numberOfInputs: 0, numberOfOutputs: 1, outputChannelCount: [2] });
    const destination = context.createMediaStreamDestination(); node.connect(destination);
    node.port.onmessage = event => { if (event.data === 'ack' && id) native?.acknowledgeCaptureAudio?.(id); };
    remove = native?.onCaptureAudio?.(packet => {
      if (packet.id !== id || closed) return;
      if (packet.error) { stopScreenCapture(stream); video?.dispatchEvent(new Event('ended')); return; }
      if (packet.pcm) { const bytes = new Uint8Array(packet.pcm); if (bytes.byteLength % 8 === 0 && bytes.byteLength <= 38400) { const samples = new Float32Array(bytes.buffer); node!.port.postMessage(samples, [samples.buffer]); } }
    });
    if (!native?.startCaptureAudio) throw Error('Scoped screen audio is unavailable.');
    const audio = await native.startCaptureAudio(nativeVideo?.captureId); id = audio.id;
    if (closed || video?.readyState === 'ended') { native.stopCaptureAudio?.(id); throw Error('Screen sharing was cancelled.'); }
    selections.set(stream, { ...selection, ...audio }); await context.resume();
    stream.addTrack(destination.stream.getAudioTracks()[0]);
    return stream;
  } catch (error) { stopScreenCapture(stream); throw error; }
}
export function captureDetails(stream: MediaStream) {
  return {
    ...selections.get(stream),
    surface: selections.get(stream)?.surface || (captureSources.get(stream) ?? stream.getVideoTracks()[0])?.getSettings().displaySurface || 'unknown',
    audioTracks: stream.getAudioTracks().map(t => ({ state: t.readyState, muted: t.muted, channelCount: t.getSettings().channelCount, sampleRate: t.getSettings().sampleRate })),
  };
}
