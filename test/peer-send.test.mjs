import test from 'node:test';
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { PeerSendQueue } from '../src/peer-send.mjs';

class Socket extends EventEmitter {
  constructor() {
    super();
    this.writableLength = 0;
    this.writableNeedDrain = false;
    this.destroyed = false;
    this.writes = [];
  }
  write(raw) {
    this.writes.push(raw);
    return !this.writableNeedDrain;
  }
  destroy() {
    this.destroyed = true;
    this.emit('close');
  }
}
test('egress respects frame/byte windows, boundary timing and FIFO while retaining receiver limits', () => {
  const socket = new Socket();
  let time = 0;
  const queue = new PeerSendQueue(
    socket,
    () => {},
    () => time,
  );
  for (let index = 0; index < 140; index++) {
    assert(queue.enqueue(Buffer.from([index])));
  }
  assert.equal(socket.writes.length, 96);
  assert.equal(queue.queue.length, 44);
  time = 9999;
  queue.flush();
  assert.equal(socket.writes.length, 96);
  time = 10000;
  queue.flush();
  assert.equal(socket.writes.length, 140);
  assert.deepEqual(
    socket.writes.map((bytes) => bytes[0]),
    Array.from({ length: 140 }, (_, index) => index),
  );
  const large = new Socket(),
    bytes = new PeerSendQueue(
      large,
      () => {},
      () => time,
    );
  bytes.enqueue(Buffer.alloc(2100008));
  bytes.enqueue(Buffer.alloc(1500000));
  assert.equal(large.writes.length, 1);
  assert.equal(bytes.queue.length, 1);
  time += 10000;
  bytes.flush();
  assert.equal(large.writes.length, 2);
});
test('slow socket has bounded queued frames/bytes and close releases retained buffers', () => {
  const socket = new Socket();
  socket.writableNeedDrain = true;
  const queue = new PeerSendQueue(socket);
  for (let index = 0; index < 64; index++) {
    assert(queue.enqueue(Buffer.alloc(1)));
  }
  assert.equal(queue.enqueue(Buffer.alloc(1)), false);
  assert(socket.destroyed);
  assert.equal(queue.bytes, 0);
  assert.equal(queue.queue.length, 0);
  const large = new Socket();
  large.writableNeedDrain = true;
  const bytes = new PeerSendQueue(large);
  bytes.enqueue(Buffer.alloc(3000000));
  assert.equal(bytes.enqueue(Buffer.alloc(2000000)), false);
  assert(large.destroyed);
});
test('backpressure drain resumes delivery without bypassing budgets', () => {
  const socket = new Socket();
  socket.writableNeedDrain = true;
  const queue = new PeerSendQueue(socket);
  queue.enqueue(Buffer.from('first'));
  queue.enqueue(Buffer.from('second'));
  assert.equal(socket.writes.length, 0);
  socket.writableNeedDrain = false;
  socket.emit('drain');
  assert.deepEqual(
    socket.writes.map((bytes) => bytes.toString()),
    ['first', 'second'],
  );
});
