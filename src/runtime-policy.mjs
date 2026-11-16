import { need } from './util.mjs';
export const NETWORK_NODE_VERSION = '26.13.1';
export function assertNetworkRuntime(version = process.versions.node) {
  need(version === NETWORK_NODE_VERSION, 'network-runtime-requires-Node-' + NETWORK_NODE_VERSION);
}
