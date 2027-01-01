// O AudioContext entrega mono a 16 kHz. Agrupa 100 ms por mensagem.
class VoicePCM extends AudioWorkletProcessor {
  constructor() {
    super();
    this.samples = new Float32Array(1600);
    this.used = 0;
    this.port.onmessage = () => {
      if (this.used) this.port.postMessage(this.samples.slice(0, this.used).buffer);
      this.port.postMessage(null);
      this.finished = true;
    };
  }
  process(inputs) {
    if (this.finished) return false;
    for (const sample of inputs[0][0] ?? []) {
      this.samples[this.used++] = sample;
      if (this.used === this.samples.length) {
        this.port.postMessage(this.samples.buffer);
        this.used = 0;
      }
    }
    return true;
  }
}
registerProcessor("voice-pcm", VoicePCM);
