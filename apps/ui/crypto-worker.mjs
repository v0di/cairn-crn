import { encryptSeed, decryptSeed, describe } from '../shared/vault.mjs';
import { construct, signTransaction } from '../shared/protocol.mjs';
let seed = null,
  wallet = null,
  timer;
function lock() {
  seed?.fill(0);
  seed = null;
  wallet = null;
  clearTimeout(timer);
}
self.onmessage = async ({ data: { id, method, params } }) => {
  try {
    let result;
    if (method === 'create') {
      lock();
      const created = crypto.getRandomValues(new Uint8Array(32));
      try {
        const envelope = await encryptSeed(created, params.network, params.password);
        result = { envelope, ...describe(envelope) };
      } finally {
        created.fill(0);
      }
    } else if (method === 'unlock') {
      lock();
      seed = await decryptSeed(params.envelope, params.password);
      wallet = describe(params.envelope);
      timer = setTimeout(lock, 300000);
      result = wallet;
    } else if (method === 'touch') {
      if (seed) {
        clearTimeout(timer);
        timer = setTimeout(lock, 300000);
      }
      result = { unlocked: Boolean(seed) };
    } else if (method === 'sign') {
      if (!seed || !wallet) {
        throw new Error('Wallet is locked. Unlock to continue.');
      }
      const built = construct(
        wallet.network,
        wallet.pub,
        params.outputs,
        params.destination,
        params.amount,
        params.fee,
        params.reserved,
      );
      result = {
        ...signTransaction(built.transaction, seed),
        fee: built.fee,
        amount: built.amount,
        destination: built.destination,
        network: wallet.network,
      };
    } else if (method === 'lock') {
      lock();
      result = { locked: true };
    } else {
      throw new Error('Unknown wallet operation');
    }
    self.postMessage({ id, result });
  } catch (e) {
    self.postMessage({ id, error: e.message });
  }
};
