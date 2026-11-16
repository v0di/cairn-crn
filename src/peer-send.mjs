// Bounded egress policy, independent of consensus. Sliding windows stay below
// the receiver's fixed-window 128-frame/4MiB limits even when epochs differ.
export class PeerSendQueue {
  constructor(socket, observe = () => {}, clock = () => performance.now(), written = () => {}) {
    this.socket = socket;
    this.observe = observe;
    this.clock = clock;
    this.written = written;
    this.queue = [];
    this.bytes = 0;
    this.sent = [];
    this.sentBytes = 0;
    socket.on('drain', () => this.flush());
    socket.on('close', () => {
      this.queue = [];
      this.bytes = 0;
      this.sent = [];
      this.sentBytes = 0;
    });
  }
  enqueue(raw) {
    if (this.socket.destroyed) {
      return false;
    }
    const total = this.bytes + this.socket.writableLength + raw.length;
    this.observe(total);
    if (this.queue.length >= 64 || total > 4 * 1024 * 1024) {
      this.socket.destroy();
      return false;
    }
    this.queue.push(raw);
    this.bytes += raw.length;
    this.flush();
    return true;
  }
  flush() {
    if (this.socket.destroyed) {
      return;
    }
    const time = this.clock();
    while (this.sent.length && time - this.sent[0].time >= 10000) {
      this.sentBytes -= this.sent.shift().bytes;
    }
    while (this.queue.length && !this.socket.writableNeedDrain) {
      const raw = this.queue[0];
      if (this.sent.length >= 96 || this.sentBytes + raw.length > 3 * 1024 * 1024) {
        break;
      }
      this.queue.shift();
      this.bytes -= raw.length;
      this.sent.push({ time, bytes: raw.length });
      this.sentBytes += raw.length;
      const ready = this.socket.write(raw);
      this.written(raw.length);
      if (!ready) {
        break;
      }
    }
  }
}
