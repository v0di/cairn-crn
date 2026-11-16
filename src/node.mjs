import { assertNetworkRuntime } from './runtime-policy.mjs';
import { Chain } from './chain.mjs';
import { Mempool } from './mempool.mjs';
import { P2P } from './p2p.mjs';
import { API } from './api.mjs';

export async function startNode(dir, net, options = {}) {
  assertNetworkRuntime();
  let chain,
    pool,
    p2p,
    api,
    stopping,
    started = false;
  const stop = () => {
    if (!stopping) {
      stopping = (async () => {
        try {
          await p2p?.stop();
        } finally {
          try {
            await api?.stop();
          } finally {
            chain?.close();
            if (started) {
              options.onStop?.();
            }
          }
        }
      })();
    }
    return stopping;
  };
  try {
    chain = new Chain(dir, net, options);
    pool = new Mempool(chain);
    p2p = new P2P(chain, pool, options);
    api = new API(chain, pool, p2p, { port: options.rpcPort, shutdown: stop });
    await p2p.start();
    await api.start();
    started = true;
    return { chain, pool, p2p, api, stop };
  } catch (error) {
    await stop();
    throw error;
  }
}
