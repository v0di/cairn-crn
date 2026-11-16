import { Capacitor, registerPlugin } from '@capacitor/core';

export const isNative = Capacitor.isNativePlatform();
export const nativeWallet = registerPlugin('CairnWallet');
export function validateGateway(value) {
  const url = new URL(value.trim());
  if (
    url.protocol !== 'https:' ||
    url.username ||
    url.password ||
    url.search ||
    url.hash ||
    !url.hostname ||
    (url.pathname !== '/' && url.pathname !== '')
  ) {
    throw new Error('Use an HTTPS node gateway URL without a path, password or query.');
  }
  return url.origin;
}
export function nativeConnection(endpoint, code) {
  return nativeWallet.connect({
    endpoint: validateGateway(endpoint),
    code: code.replace(/[\s-]/g, '').toLowerCase(),
  });
}
export function nativeCall(method, params = {}) {
  if (!['status', 'balance', 'utxos', 'history', 'transaction', 'submit-tx'].includes(method)) {
    throw new Error('Unsupported wallet request');
  }
  return nativeWallet.rpc({ method, params });
}
