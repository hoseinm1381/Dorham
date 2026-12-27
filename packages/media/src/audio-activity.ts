// Meter incoming audio before playback volume, with a short tail so quiet speech
// remains visible between syllables. This detects activity, not speech content.
export class AudioActivityMeter {
  private samples: Float32Array<ArrayBuffer>;
  private activeUntil = 0;
  constructor(private analyser: AnalyserNode) {
    analyser.fftSize = 1024;
    this.samples = new Float32Array(analyser.fftSize);
  }
  speaking(allowed = true, now = performance.now()) {
    if (!allowed) { this.activeUntil = 0; return false; }
    this.analyser.getFloatTimeDomainData(this.samples);
    let energy = 0;
    for (const sample of this.samples) energy += sample * sample;
    const rms = Math.sqrt(energy / this.samples.length);
    if (rms >= 0.0025) this.activeUntil = now + 350;
    return now < this.activeUntil;
  }
}
