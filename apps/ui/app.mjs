import QRCode from 'qrcode';
import { scannedAddress, parsePairingQR, pairingQR } from '../shared/qr.mjs';
import { scanQR } from './scan.mjs';
let pendingPairingExpiry = 0;
import { nodeData, committedOutput } from '../shared/node-data.mjs';
import { isNative, nativeWallet, nativeCall, nativeConnection } from './mobile.mjs';
let nativeImportEnvelope = null;
import {
  canonical,
  coins,
  grains,
  decodeAddress,
  address,
  bytes,
  inspect,
} from '../shared/protocol.mjs';
import { validateEnvelope, describe } from '../shared/vault.mjs';
import * as store from './storage.mjs';

const paths = {
  overview: 'M3 3h6v6H3zM15 3h6v6h-6zM3 15h6v6H3zM15 15h6v6h-6z',
  activity: 'M12 8v5l3 2M3 11a9 9 0 1 1 3 8M3 4v7h7',
  send: 'M6 18 18 6M6 6h12v12',
  camera: 'M4 7h4l2-3h4l2 3h4v13H4zM8 13a4 4 0 1 0 8 0 4 4 0 0 0-8 0',
  receive: 'M18 6 6 18M6 6v12h12',
  shield: 'M12 3 4.5 6v5c0 5 7.5 10 7.5 10s7.5-5 7.5-10V6ZM8.5 11.5l2.5 2.5 4.5-5',
  settings: 'M4 6h16M4 12h16M4 18h16M8 3v6M16 9v6M10 15v6',
  lock: 'M6 10h12v11H6zM8 10V7a4 4 0 0 1 8 0v3M12 14v3',
  unlock: 'M6 10h12v11H6zM8 10V7a4 4 0 0 1 7-2M12 14v3',
  wallet: 'M4 6V4h14v4M3 8h18v13H3zM16 12h5v5h-5z',
  chevron: 'm9 5 7 7-7 7',
  down: 'm6 9 6 6 6-6',
  refresh: 'M20 10a8 8 0 0 0-14-5L3 8M3 3v5h5M4 14a8 8 0 0 0 14 5l3-3M21 21v-5h-5',
  eye: 'M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6-10-6-10-6ZM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6',
  backup: 'M6 4h9l4 4v13H5V4ZM14 4v5h5M12 12v6M9 15l3 3 3-3',
  phone: 'M7 2h10v20H7zM10 5h4M11 19h2',
  check: 'm5 12 4 4L19 6',
  copy: 'M9 8h11v13H9zM5 16H3V3h11v2',
  close: 'm6 6 12 12M18 6 6 18',
  search: 'M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14ZM15 15l6 6',
  globe: 'M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20ZM2 12h20M12 2c-5 5-5 15 0 20M12 2c5 5 5 15 0 20',
  info: 'M12 11v6M12 7v.1M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20',
  mining:
    'M10 5a8 8 0 1 0 8 8M7 11h5M7 15h5M18 2l1.5 3.5L23 7l-3.5 1.5L18 12l-1.5-3.5L13 7l3.5-1.5Z',
  appearance: 'M12 3a9 9 0 1 0 9 9c-5 3-12-4-9-9Z',
  computer: 'M3 4h18v13H3zM8 21h8M12 17v4',
  plus: 'M12 4v16M4 12h16',
};
const icon = (name, cls = '') =>
  `<svg class="${cls}" viewBox="0 0 24 24" aria-hidden="true"><path d="${paths[name] || paths.info}"/></svg>`;
const mark = () =>
  '<svg class="brandmark" viewBox="0 0 36 40" aria-hidden="true"><path d="M8 33c-4 0-6 2-5 4s6 3 15 3 15-1 15-4-5-4-10-4Zm3-10c-4 0-7 2-6 5s6 3 13 3 12-1 12-4-5-4-10-4Zm3-11c-4 0-7 2-6 5s5 4 10 4 9-2 9-5-5-4-8-4Zm2-11c-3 0-5 2-5 5s3 4 7 4 7-2 7-4-4-5-7-5Z"/></svg>';
const esc = (value) =>
  String(value ?? '').replace(
    /[&<>"']/g,
    (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c],
  );
const short = (value) => (value ? value.slice(0, 9) + '…' + value.slice(-6) : '—');
const $ = (id) => document.getElementById(id),
  desktop = Boolean(window.cairnDesktop);
const appVersion = '0.3.1';
const state = {
  route: 'overview',
  wallets: [],
  wallet: null,
  session: null,
  node: null,
  balance: null,
  history: [],
  online: false,
  error: '',
  unlocked: false,
  hidden: false,
  loading: false,
  filter: 'all',
  query: '',
  draft: {},
  busy: false,
};
let worker,
  pending = new Map(),
  counter = 0,
  idle,
  background,
  toastTimer,
  refreshing = false,
  requestGeneration = 0;
const transactions = new Map();
const art = () =>
  '<div class="balance-art" aria-hidden="true"><div class="orbit"></div><div class="orbit"></div><div class="stone s1"></div><div class="stone s2"></div><div class="stone s3"></div><div class="stone s4"></div></div>';
function toast(text) {
  $('toast').textContent = text;
  $('toast').classList.add('visible');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => $('toast').classList.remove('visible'), 4500);
}
function errorMessage(e) {
  return e.message.replace(/^Error invoking remote method '[^']+': Error: /, '');
}
function newWorker() {
  if (worker) {
    worker.terminate();
  }
  for (const p of pending.values()) {
    p.reject(new Error('Wallet locked'));
  }
  pending.clear();
  worker = new Worker('./crypto-worker.js', { type: 'module' });
  worker.onmessage = ({ data }) => {
    const p = pending.get(data.id);
    if (!p) {
      return;
    }
    pending.delete(data.id);
    if (data.error) {
      p.reject(new Error(data.error));
    } else {
      p.resolve(data.result);
    }
  };
  worker.onerror = () => {
    for (const p of pending.values()) {
      p.reject(new Error('Wallet worker stopped. Lock and try again.'));
    }
    pending.clear();
  };
}
function cryptoCall(method, params) {
  if (!worker) {
    newWorker();
  }
  return new Promise((resolve, reject) => {
    const id = ++counter;
    pending.set(id, { resolve, reject });
    worker.postMessage({ id, method, params });
  });
}
function lock(notify = true) {
  clearTimeout(idle);
  worker?.terminate();
  worker = null;
  for (const p of pending.values()) {
    p.reject(new Error('Wallet locked'));
  }
  pending.clear();
  state.unlocked = false;
  if (isNative) {
    nativeWallet.secure({ unlocked: false }).catch(() => {});
  }
  document.querySelectorAll('input[type=password]').forEach((x) => (x.value = ''));
  if ($('dialog').open) {
    $('dialog').close();
  }
  render();
  if (notify) {
    toast('Wallet locked. Your keys stay on this device.');
  }
}
function touch() {
  if (!state.unlocked) {
    return;
  }
  clearTimeout(idle);
  idle = setTimeout(() => lock(), 300000);
  cryptoCall('touch', {})
    .then((result) => {
      if (!result.unlocked) {
        lock(false);
      }
    })
    .catch(() => lock(false));
}
async function call(method, params = {}) {
  if (isNative) {
    try {
      return nodeData(method, await nativeCall(method, params), params);
    } catch (error) {
      if (/Pair this device|pairing.*expired/i.test(error.message)) {
        state.session = { ...state.session, authenticated: false };
        state.online = false;
      }
      throw error;
    }
  }
  if (desktop) {
    return nodeData(method, await window.cairnDesktop.call(method, params), params);
  }
  const response = await fetch('/api/rpc', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: canonical({ method, params }),
    credentials: 'same-origin',
    signal: AbortSignal.timeout(10000),
  });
  const data = await response.json();
  if (response.status === 401) {
    state.session = { ...state.session, authenticated: false };
    state.online = false;
  }
  if (!response.ok || data.error) {
    throw new Error(data.error || 'Unable to reach your node');
  }
  return nodeData(method, data.result, params);
}
async function initialise() {
  state.wallets = await store.all('wallets');
  const current = await store.get('settings', 'current');
  state.wallet = state.wallets.find((w) => w.id === current?.wallet) || state.wallets[0] || null;
  render();
  try {
    state.session = isNative
      ? await nativeWallet.info()
      : desktop
        ? await window.cairnDesktop.info()
        : await (await fetch('/api/session')).json();
    if (state.session.authenticated) {
      await refresh();
    } else {
      render();
    }
  } catch {
    state.error = 'Your node is offline. Reconnect to refresh balances.';
    if (state.wallet) {
      const saved = await store.get('snapshots', state.wallet.id);
      if (saved) {
        state.session = { authenticated: true, network: state.wallet.network, offline: true };
        state.balance = saved.balance;
        state.history = saved.history;
      }
    }
    render();
  }
}
async function paged(method, params, key) {
  let first = await call(method, params),
    list = [...first[key]],
    next = first.next;
  while (next !== null && next !== undefined) {
    if (list.length >= 4096) {
      throw new Error('History limit reached. Use the Cairn CLI for this larger wallet.');
    }
    const page = await call(method, { ...params, offset: next });
    if (page.tip !== first.tip) {
      throw new Error('The chain changed. Refresh to scan the new tip.');
    }
    list.push(...page[key]);
    next = page.next;
  }
  return { ...first, [key]: list };
}
async function reconcile() {
  const intents = (await store.all('intents')).filter((x) => x.wallet === state.wallet.id);
  for (const intent of intents) {
    const status = await call('transaction', { txid: intent.id });
    if (status.state === 'confirmed' && intent.state !== 'confirmed') {
      await store.release(intent);
    } else if (status.state === 'mempool') {
      await store.renew(intent, 'broadcast');
    } else if (status.state === 'unknown' && intent.state === 'confirmed') {
      await store.renew(intent, 'reorg-unknown');
    }
  }
}
async function tx(rawId) {
  if (!transactions.has(rawId)) {
    const result = await call('transaction', { txid: rawId });
    if (!result.raw) {
      return null;
    }
    transactions.set(rawId, inspect(result.raw));
  }
  return transactions.get(rawId);
}
async function activity(record) {
  const t = await tx(record.txid);
  if (!t) {
    return { ...record, amount: null, title: 'Transaction', counterparty: record.txid };
  }
  let amount = t.outputs
    .filter((o) => o.pub === state.wallet.pub)
    .reduce((n, o) => n + BigInt(o.amount), 0n);
  let outgoing = false;
  for (const input of t.inputs.filter((i) => i.pub === state.wallet.pub)) {
    outgoing = true;
    const previous = await tx(input.txid);
    if (!previous?.outputs[input.index]) {
      return { ...record, amount: null, title: 'Transaction', counterparty: record.txid };
    }
    amount -= BigInt(previous.outputs[input.index].amount);
  }
  const other = t.outputs.find((o) => o.pub !== state.wallet.pub);
  return {
    ...record,
    amount: String(amount),
    title: record.coinbase ? 'Mining reward' : outgoing ? 'Sent CRN' : 'Received CRN',
    counterparty: other ? address(state.wallet.network, bytes(other.pub)) : record.txid,
    direction: amount >= 0n ? 'in' : 'out',
  };
}
async function refresh() {
  if (refreshing) {
    return;
  }
  refreshing = true;
  state.loading = true;
  const generation = requestGeneration;
  render();
  try {
    const node = await call('status');
    state.node = node;
    state.online = true;
    state.error = '';
    if (state.wallet) {
      if (node.network !== state.wallet.network) {
        throw new Error(
          `This wallet uses ${state.wallet.network}. Connect a matching node to continue.`,
        );
      }
      await reconcile();
      const data = await paged('utxos', { address: state.wallet.address }, 'outputs');
      const held = new Set(await store.reserved(state.wallet.id));
      let local = 0n;
      for (const output of data.outputs) {
        if (output.mature && !output.reserved && held.has(output.txid + ':' + output.index)) {
          local += BigInt(output.amount);
        }
      }
      if (generation !== requestGeneration) {
        return;
      }
      state.balance = {
        ...data,
        reserved: String(BigInt(data.reserved) + local),
        spendable: String(BigInt(data.spendable) - local),
      };
      const records = (
        await paged('history', { address: state.wallet.address }, 'transactions')
      ).transactions.sort((a, b) => (b.height ?? Infinity) - (a.height ?? Infinity));
      const rows = [];
      for (const record of records.slice(0, 40)) {
        rows.push(await activity(record));
      }
      const known = new Set(records.map((record) => record.txid));
      for (const intent of (await store.all('intents')).filter(
        (x) => x.wallet === state.wallet.id && !known.has(x.id) && x.state !== 'confirmed',
      )) {
        rows.unshift({
          txid: intent.id,
          amount: String(-BigInt(intent.amount) - BigInt(intent.fee)),
          title: 'Sent CRN',
          counterparty: intent.destination,
          direction: 'out',
          height: null,
          confirmations: 0,
          localState: intent.state,
        });
      }
      if (generation !== requestGeneration) {
        return;
      }
      state.history = rows.slice(0, 40);
      await store.put('snapshots', {
        id: state.wallet.id,
        balance: state.balance,
        history: state.history,
        updated: Date.now(),
      });
    }
  } catch (e) {
    state.error = errorMessage(e);
    if (!state.node || /fetch|timeout|connect|offline|Unable/i.test(e.message)) {
      state.online = false;
    }
    if (state.wallet && !state.balance) {
      const saved = await store.get('snapshots', state.wallet.id);
      if (saved) {
        state.balance = saved.balance;
        state.history = saved.history;
      }
    }
  } finally {
    state.loading = false;
    refreshing = false;
    render();
  }
}
function nav(route, label, name) {
  return `<button class="nav-item ${state.route === route ? 'active' : ''}" aria-label="${label}" data-route="${route}" ${state.route === route ? 'aria-current="page"' : ''}>${icon(name)}<span>${label}</span></button>`;
}
function render() {
  const focusId = document.activeElement?.id;
  const selection = document.activeElement?.selectionStart;
  const w = state.wallet,
    b = state.balance,
    net = w?.network || state.node?.network || state.session?.network || 'regtest';
  const names = {
    overview: ['Overview', 'A clear view of your Cairn. All in one place.'],
    activity: ['Activity', 'Every payment. Every confirmation.'],
    send: ['Send CRN', 'A simple payment, signed on your device.'],
    receive: ['Receive CRN', 'Your address. Ready when you are.'],
    settings: ['Settings', 'Make your wallet feel like yours.'],
  };
  const [title, subtitle] = names[state.route];
  $('app').innerHTML =
    `<aside class="sidebar"><div class="brand">${mark()}<span>Cairn<small>Your personal wallet</small></span></div><div class="nav-label">YOUR WORKSPACE</div><nav>${nav('overview', 'Overview', 'overview')}${nav('activity', 'Activity', 'activity')}${nav('send', 'Send', 'send')}${nav('receive', 'Receive', 'receive')}<div class="nav-label manage">MANAGE</div><button class="nav-item" aria-label="Backup and recovery" data-action="backup">${icon('shield')}<span>Backup & recovery</span></button>${nav('settings', 'Settings', 'settings')}</nav><div class="sidebar-bottom"><div class="device-caption">${icon('computer')} On this device</div>Your keys are encrypted locally.<br>No account. Just your Cairn.<br><span class="network-tag">v${appVersion}</span></div></aside><div class="main"><header class="topbar"><div class="mobile-brand">${mark()}Cairn</div><button class="wallet-picker" data-action="wallets"><span class="wallet-avatar">${icon('wallet')}</span><span>${esc(w?.name || 'Your personal wallet')}<small>${w ? esc(short(w.address)) : 'A place for your CRN'}</small></span>${icon('down')}</button><div class="top-right"><span class="network-tag">${esc(net[0].toUpperCase() + net.slice(1))}</span><span class="status ${state.online ? '' : 'offline'}"><i></i>${state.online ? 'Node connected' : 'Not connected'}</span><span class="top-separator"></span><button class="icon-button ${state.loading ? 'spinning' : ''}" data-action="refresh" aria-label="Refresh wallet">${icon('refresh')}</button><button class="icon-button" data-action="${state.unlocked ? 'lock' : 'unlock'}" aria-label="${state.unlocked ? 'Lock wallet' : 'Unlock wallet'}">${icon(state.unlocked ? 'unlock' : 'lock')}</button></div></header><main id="content" class="content"><div class="page-intro"><div><p class="eyebrow">YOUR WALLET, YOUR WAY</p><h1>${title}</h1><p class="page-subtitle">${subtitle}</p></div><button class="small-outline" data-action="wallets">${icon('wallet')}${esc(w?.name || 'Add a wallet')}${icon('down')}</button></div>${state.error ? `<div class="error-banner" role="alert">${icon('info')}<span>${esc(state.error)}</span></div>` : ''}${!state.session?.authenticated && !(isNative && w) ? connectCard() : !w ? onboard() : state.route === 'overview' ? overview(b) : state.route === 'activity' ? activityPage() : state.route === 'send' ? sendPage() : state.route === 'receive' ? receivePage() : settingsPage()}<footer class="footer"><span>${icon('shield')}Your keys. Your coins. Always.</span><span>Cairn Wallet <span>·</span> ${esc(net)} <span>·</span> v${appVersion}</span></footer></main></div><nav class="mobile-nav" aria-label="Wallet navigation"><button data-route="overview" class="${state.route === 'overview' ? 'active' : ''}">${icon('overview')}Overview</button><button data-route="activity" class="${state.route === 'activity' ? 'active' : ''}">${icon('activity')}Activity</button><button data-route="send" class="send"><span class="send-circle">${icon('send')}</span>Send</button><button data-route="receive" class="${state.route === 'receive' ? 'active' : ''}">${icon('receive')}Receive</button><button data-route="settings" class="${state.route === 'settings' ? 'active' : ''}">${icon('settings')}Settings</button></nav>`;
  if (state.route === 'receive' && w && (state.session?.authenticated || isNative)) {
    drawQR(w.address);
  }
  const focused = focusId && document.getElementById(focusId);
  if (focused && $('app').contains(focused)) {
    focused.focus();
    if (typeof selection === 'number' && focused.setSelectionRange) {
      focused.setSelectionRange(selection, selection);
    }
  }
}
function connectCard() {
  if (isNative) {
    return `<section class="card onboard"><div><span class="pill">YOUR KEYS. ON YOUR DEVICE.</span><h2>Your Cairn.<br>In your pocket.</h2><p>Create a wallet offline, or connect your own HTTPS node gateway for balances and payments.</p><div class="actions"><button class="primary" data-action="connect">Connect your node</button><button class="secondary" data-action="create">Create a wallet</button><button class="text-button" data-action="import">Import backup</button></div></div>${art()}</section>`;
  }
  return `<section class="card onboard"><div><span class="pill">YOUR DEVICE. YOUR CONNECTION.</span><h2>Meet your personal<br>Cairn wallet.</h2><p>Connect to your own node to get started. Your wallet and private keys stay right here, on this device.</p><div class="actions"><button class="primary" data-action="connect">${icon('globe')}Connect your node</button><button class="secondary" data-action="install">${icon('phone')}Get the phone app</button></div></div>${art()}</section>`;
}
function onboard() {
  return `<section class="card onboard"><div><span class="pill">A FRESH START</span><h2>A little space for<br>what’s yours.</h2><p>Create your encrypted wallet in a few moments. Already have a Cairn wallet? Bring your backup with you.</p><div class="actions"><button class="primary" data-action="create">${icon('plus')}Create a wallet</button><button class="secondary" data-action="import">${icon('backup')}Import backup</button></div><p class="form-foot">No recovery phrase. Your encrypted backup and password are your recovery.</p></div>${art()}</section>`;
}
function overview(b) {
  const value = b ? coins(b.spendable) : '—';
  return `<div class="dashboard"><section class="card balance-card"><div class="balance-heading">Spendable balance <button data-action="hide" aria-label="${state.hidden ? 'Show' : 'Hide'} balances">${icon('eye')}</button><span class="coin-symbol">${mark()}CRN</span></div><div class="balance-number">${state.hidden ? '••••••' : esc(value)}<small class="currency">CRN</small></div><div class="balance-caption">${icon('wallet')}Ready to send from your personal wallet</div><div class="actions"><button class="primary" data-route="send">${icon('send')}Send</button><button class="secondary" data-route="receive">${icon('receive')}Receive</button></div>${art()}<div class="balance-bottom">${icon('shield')}Self-custody. By design.<span>${state.online ? 'Live from your node' : 'Saved offline view'}</span></div></section><section class="card protection"><div class="shield-bubble">${icon('shield')}</div><h3>Your keys. Only yours.</h3><p>Your wallet is encrypted on this device. An encrypted backup keeps your next chapter covered.</p><button class="text-button" data-action="backup">${state.wallet.backedUpAt ? 'Download another backup' : 'Back up your wallet'}${icon('chevron')}</button><span class="protected-tag">${icon(state.unlocked ? 'unlock' : 'lock')}${state.unlocked ? 'Unlocked on this device' : 'Encrypted & locked'}</span></section><div class="stats">${stat('Confirmed balance', b?.confirmed, 'wallet')}${stat('Unconfirmed change', b?.unconfirmed, 'activity')}${stat('Awaiting maturity', b?.immature, 'activity')}${stat('Reserved for sends', b?.reserved, 'shield')}</div><section class="card activity"><div class="section-heading"><h2>Recent activity</h2><button class="text-button" data-route="activity">View all activity ${icon('chevron')}</button></div>${activityTable(state.history.slice(0, 4))}</section><div class="lower-grid"><section class="card mini-card"><span class="icon">${icon('globe')}</span><div><h3>${state.online ? 'Your node is connected' : 'Your node connection'}</h3><p>${state.node ? 'Block #' + state.node.height.toLocaleString() + ' · ' + esc(state.node.network) : 'Connect to see the latest chain'}</p></div><button data-route="settings" aria-label="Connection settings">${icon('chevron')}</button></section><section class="card mini-card"><span class="icon">${icon('phone')}</span><div><h3>Cairn, wherever you are.</h3><p>Take your wallet to your phone.</p></div><button data-action="install" aria-label="Set up the phone app">${icon('chevron')}</button></section></div></div>`;
}
function stat(label, value, name) {
  return `<section class="card stat"><span class="stat-icon">${icon(name)}</span><div><div class="stat-label">${label}</div><div class="stat-value">${state.hidden ? '••••' : value === undefined ? '—' : esc(coins(value))}<small class="currency">CRN</small></div></div></section>`;
}
function activityTable(rows) {
  return !rows.length
    ? `<div class="empty">${icon('activity')}<h3>Your story starts here.</h3><p>Your received coins and payments will appear here as they arrive.</p><button class="secondary" data-route="receive">${icon('receive')}Receive your first CRN</button></div>`
    : `<div class="table-head"><span>Transaction</span><span>Status</span><span>Included in</span><span>Amount</span></div>${rows.map((row) => `<button class="activity-row" data-tx="${esc(row.txid)}"><span class="tx-label"><span class="tx-icon ${row.coinbase ? 'mined' : row.direction === 'in' ? 'in' : ''}">${icon(row.coinbase ? 'mining' : row.direction === 'in' ? 'receive' : 'send')}</span><span><strong>${esc(row.title)}</strong><small>${esc(short(row.counterparty))}</small></span></span><span class="tx-status ${row.confirmations ? '' : 'pending'}">${icon(row.confirmations ? 'check' : 'activity')}${row.confirmations ? 'Confirmed' : row.localState ? 'Check payment' : 'Pending'}</span><span class="tx-block">${row.height ? 'Block #' + row.height.toLocaleString() : 'Awaiting a block'}</span><span class="tx-amount ${row.direction === 'in' ? 'in' : ''}">${state.hidden ? '••••' : row.amount === null ? '—' : (BigInt(row.amount) >= 0n ? '+' : '') + esc(coins(row.amount))}<small class="currency">CRN</small></span></button>`).join('')}`;
}
function activityPage() {
  const query = state.query.toLowerCase(),
    rows = state.history.filter(
      (r) =>
        (state.filter === 'all' || r.direction === state.filter) &&
        (!query || (r.txid + r.counterparty + r.title).toLowerCase().includes(query)),
    );
  return `<section class="card activity"><div class="filter-bar"><div class="search">${icon('search')}<input id="search-input" placeholder="Search transactions or addresses" aria-label="Search activity" value="${esc(state.query)}"></div><select id="activity-filter" aria-label="Filter activity"><option value="all" ${state.filter === 'all' ? 'selected' : ''}>All activity</option><option value="in" ${state.filter === 'in' ? 'selected' : ''}>Received</option><option value="out" ${state.filter === 'out' ? 'selected' : ''}>Sent</option></select></div><div id="filtered-rows">${activityTable(rows)}</div></section><p class="form-foot">Showing up to 40 recent transactions, with confirmations from your current best chain.</p>`;
}
function sendPage() {
  return `<div class="form-layout"><form id="send-form" class="card form-card"><h2>Where are we sending?</h2><div class="field"><label for="destination">Recipient address</label><div class="recipient-input"><input id="destination" name="destination" autocomplete="off" autocapitalize="off" spellcheck="false" placeholder="Paste a ${esc(state.wallet.network)} Cairn address" value="${esc(state.draft.destination || '')}" required>${scanControl('scan-address', 'Scan QR')}</div><span class="hint">Sending on ${esc(state.wallet.network)}. Check the address with your recipient.</span></div><div class="field"><label for="amount">Amount</label><div class="amount-field"><input id="amount" name="amount" inputmode="decimal" autocomplete="off" placeholder="0.00" value="${esc(state.draft.amount || '')}" required><button type="button" class="max-button" data-action="max">MAX</button><span>CRN</span></div><span class="hint balance-hint"><span>Available <span data-private-balance>${state.hidden ? '••••••' : esc(coins(state.balance?.spendable || '0'))}</span> <span class="currency">CRN</span></span><button type="button" class="balance-visibility" data-action="hide" aria-label="${state.hidden ? 'Show' : 'Hide'} balances">${icon('eye')}</button></span></div><div class="form-divider"></div><div class="form-line"><span>Network fee</span><strong>0.00001 <span class="currency">CRN</span></strong></div><div class="form-line"><span>Wallet</span><strong>${esc(state.wallet.name)}</strong></div><div class="notice">${icon('shield')}You’ll review the address, exact amount and fee before anything is broadcast.</div><div id="send-error" class="modal-error" role="alert"></div><button class="primary full" type="submit" ${!state.online ? 'disabled' : ''}>Review payment ${icon('chevron')}</button><div class="form-foot">Signed locally. Sent directly to your node.</div></form><aside class="card info-card"><div class="shield-bubble">${icon('wallet')}</div><h3>Your spendable balance</h3><div class="balance-number">${state.hidden ? '••••••' : esc(coins(state.balance?.spendable || '0'))}<small class="currency">CRN</small></div><p>New mining rewards need time to mature. Reserved funds are held for payments already being processed.</p><div class="form-divider"></div><h3>A moment to double-check.</h3><p>Cairn payments can’t be recalled once confirmed. Always confirm your recipient’s address.</p></aside></div>`;
}
function scanControl(action, label) {
  return isNative
    ? '<button type="button" class="secondary scan-button" data-action="' +
        esc(action) +
        '">' +
        icon('camera') +
        esc(label) +
        '</button>'
    : '';
}
async function scanAddress() {
  const wallet = state.wallet;
  if (!wallet) {
    throw new Error('Choose a wallet first.');
  }
  const value = await scanQR('address');
  if (value === null) {
    return;
  }
  if (state.wallet?.id !== wallet.id) {
    throw new Error('Wallet changed. Scan again.');
  }
  state.draft.destination = scannedAddress(value, wallet.network);
  state.route = 'send';
  render();
  $('destination').focus();
  toast('Address scanned. Check it with your recipient before sending.');
}
async function scanPairing() {
  const value = await scanQR('pairing');
  if (value === null) {
    return;
  }
  const data = parsePairingQR(value);
  if (state.wallet && data.network !== state.wallet.network) {
    throw new Error('The QR node network differs from this wallet.');
  }
  if (!$('native-pair-form')) {
    await connect();
  }
  $('gateway-url').value = data.endpoint;
  $('native-code').value = data.code;
  pendingPairingExpiry = data.expires;
  $('pair-scan-note').textContent =
    data.network.toUpperCase() +
    ' node: ' +
    data.endpoint +
    '. Review this connection, then tap Pair this phone.';
}
function receivePage() {
  return `<section class="card receive-card"><span class="pill">${esc(state.wallet.network.toUpperCase())}</span><h2 class="receive-title">A place for your Cairn.</h2><p>Share this address to receive CRN.</p><div class="qr-wrap"><img id="receive-qr" alt="QR code for your Cairn receiving address" width="180" height="180"></div><div class="address-box" id="receiving-address">${esc(state.wallet.address)}</div><div class="actions"><button class="primary" data-action="copy-address">${icon('copy')}Copy address</button><button class="secondary" data-action="share-address">${icon('send')}Share</button></div><div class="notice">${icon('info')}Only send ${esc(state.wallet.network)} CRN to this address. This address is public; your private key stays encrypted on this device.</div></section>`;
}
function settingsPage() {
  const preference = window.cairnAppearance.preference;
  return `<section class="card settings-card"><h2 class="settings-title">Appearance</h2><div class="settings-row appearance-row">${icon('appearance')}<div><label for="appearance"><strong>Color theme</strong></label><p>Choose a look for this device.</p></div><select id="appearance" aria-label="Color theme">${[
    ['system', 'System'],
    ['light', 'Light'],
    ['dark', 'Dark'],
  ]
    .map(
      ([value, label]) =>
        `<option value="${value}" ${preference === value ? 'selected' : ''}>${label}</option>`,
    )
    .join(
      '',
    )}</select></div></section><section class="card settings-card"><h2 class="settings-title">Your wallet</h2><div class="settings-row">${icon('wallet')}<div><strong>${esc(state.wallet.name)}</strong><p>${esc(state.wallet.network)} · ${esc(short(state.wallet.address))}</p></div><button class="secondary" data-action="rename">Rename</button></div><div class="settings-row">${icon('lock')}<div><strong>${state.unlocked ? 'Wallet unlocked' : 'Wallet locked'}</strong><p>Auto-locks after five minutes, or shortly after you leave the app.</p></div><button class="secondary" data-action="${state.unlocked ? 'lock' : 'unlock'}">${state.unlocked ? 'Lock now' : 'Unlock'}</button></div><div class="settings-row">${icon('backup')}<div><strong>Encrypted wallet backup</strong><p>${state.wallet.backedUpAt ? 'Last download requested ' + new Date(state.wallet.backedUpAt).toLocaleDateString() : 'Keep an independent copy of your wallet and password.'}</p></div><button class="secondary" data-action="backup">Download</button></div><div class="settings-row">${icon('plus')}<div><strong>Another wallet, another space.</strong><p>Create a new wallet or restore a Cairn .wallet backup.</p></div><button class="text-button" data-action="wallets">Manage ${icon('chevron')}</button></div></section><section class="card settings-card"><h2 class="settings-title">Connection & device</h2><div class="settings-row">${icon('globe')}<div><strong>${state.online ? 'Connected to your node' : 'Node offline'}</strong><p>${state.node ? 'Block #' + state.node.height.toLocaleString() + ' · ' + esc(state.node.network) : 'Select or pair with your own full node.'}</p></div><button class="secondary" data-action="connect">${desktop ? 'Change node' : 'Reconnect'}</button></div><div class="settings-row">${icon('phone')}<div><strong>Cairn on your phone</strong><p>Install the app on iPhone or Android.</p></div><button class="secondary" data-action="install">Set up</button></div><div class="settings-row">${icon('shield')}<div><strong>Local by design</strong><p>Signing stays on this device. Browser storage can be cleared or evicted; your encrypted backup is essential for recovery.</p></div></div></section>`;
}
async function drawQR(value, target = 'receive-qr') {
  const img = $(target);
  const src = await QRCode.toDataURL(value, {
    width: 240,
    margin: 4,
    color: { dark: '#57406e', light: '#ffffff' },
    errorCorrectionLevel: 'M',
  });
  if (img?.isConnected) {
    img.src = src;
  }
}
function modal(title, content) {
  const d = $('dialog');
  d.innerHTML = `<div class="modal-head"><h2 id="dialog-title">${title}</h2><button class="icon-button" data-action="close" aria-label="Close dialog">${icon('close')}</button></div><div class="modal-content">${content}</div>`;
  if (!d.open) {
    d.showModal();
  }
  d.querySelector('input')?.focus();
}
function modalError(e) {
  const target = ($('dialog').open ? $('modal-error') : null) || $('send-error');
  if (target) {
    target.textContent = errorMessage(e);
  } else {
    toast(errorMessage(e));
  }
}
async function busy(button, fn) {
  if (state.busy) {
    return;
  }
  state.busy = true;
  const label = button?.textContent;
  if (button) {
    button.disabled = true;
    button.textContent = 'One moment…';
  }
  try {
    await fn();
  } catch (e) {
    modalError(e);
  } finally {
    state.busy = false;
    if (button?.isConnected) {
      button.disabled = false;
      button.textContent = label;
    }
  }
}
function createDialog() {
  modal(
    'Your own little corner.',
    `<p>A new encrypted wallet, just for you.</p><form id="create-form">${isNative && !state.session?.authenticated ? '<div class="field"><label for="wallet-network">Network</label><select id="wallet-network" name="network"><option value="mainnet">Mainnet</option><option value="testnet">Testnet</option><option value="regtest">Regtest</option></select></div>' : ''}<div class="field"><label for="wallet-name">Wallet name</label><input id="wallet-name" name="name" value="Personal wallet" maxlength="32" required></div><div class="field"><label for="create-password">Choose a password</label><input id="create-password" name="password" type="password" autocomplete="new-password" minlength="12" required><span class="hint">At least 12 characters. There’s no password reset.</span></div><div class="field"><label for="repeat-password">Confirm password</label><input id="repeat-password" name="repeat" type="password" autocomplete="new-password" minlength="12" required></div><div class="notice">${icon('shield')}Your encrypted backup + password recover this wallet. Keep both safe.</div><div id="modal-error" class="modal-error" role="alert"></div><button class="primary full">Create wallet ${icon('chevron')}</button></form>`,
  );
}
function importDialog() {
  nativeImportEnvelope = null;
  modal(
    'Welcome back.',
    `<p>Restore an encrypted Cairn .wallet backup. It works with backups from the CLI, desktop and phone app.</p><form id="import-form"><div class="field"><label for="backup-file">Encrypted backup</label>${isNative ? '<button type="button" class="secondary full" data-action="pick-backup">Choose encrypted backup</button><span id="selected-backup" class="hint">No file selected</span>' : '<input id="backup-file" name="backup" type="file" accept=".wallet,application/json" required>'}</div><div class="field"><label for="import-password">Wallet password</label><input id="import-password" name="password" type="password" autocomplete="current-password" required></div><div id="modal-error" class="modal-error" role="alert"></div><button class="primary full">Restore wallet ${icon('backup')}</button></form>`,
  );
}
async function saveWallet(envelope, name) {
  validateEnvelope(envelope);
  const details = describe(envelope);
  const existing = state.wallets.find(
    (w) => w.pub === details.pub && w.network === details.network,
  );
  if (existing) {
    await selectWallet(existing);
    return;
  }
  const wallet = {
    id: details.network + ':' + details.pub,
    name: name.slice(0, 32) || 'Personal wallet',
    envelope,
    ...details,
    created: Date.now(),
  };
  await store.put('wallets', wallet);
  state.wallets.push(wallet);
  await selectWallet(wallet);
}
async function selectWallet(wallet) {
  lock(false);
  requestGeneration++;
  state.wallet = wallet;
  state.balance = null;
  state.history = [];
  state.route = 'overview';
  await store.put('settings', { id: 'current', wallet: wallet.id });
  $('dialog').close();
  await refresh();
}
function unlockDialog(after) {
  if (!state.wallet) {
    return createDialog();
  }
  modal(
    'A little privacy, unlocked.',
    `<p>Unlock ${esc(state.wallet.name)} on this device. Your password never goes to your node.</p><form id="unlock-form"><div class="field"><label for="unlock-password">Wallet password</label><input id="unlock-password" name="password" type="password" autocomplete="current-password" required></div><div id="modal-error" class="modal-error" role="alert"></div><button class="primary full">Unlock wallet ${icon('unlock')}</button></form>`,
  );
  $('unlock-form').onsubmit = (e) => {
    e.preventDefault();
    busy(e.submitter, async () => {
      newWorker();
      const input = e.target.elements.password;
      const password = input.value;
      input.value = '';
      await cryptoCall('unlock', { envelope: state.wallet.envelope, password });
      state.unlocked = true;
      if (isNative) {
        await nativeWallet.secure({ unlocked: true });
      }
      touch();
      $('dialog').close();
      render();
      if (after) {
        after();
      } else {
        toast('Unlocked. You’re ready when you are.');
      }
    });
  };
}
async function connect() {
  if (isNative) {
    pendingPairingExpiry = 0;
    modal(
      'Connect your own node.',
      `<p>Enter your HTTPS wallet gateway URL and its one-time pairing code. Your private keys and password stay on this phone.</p><form id="native-pair-form">${scanControl('scan-pair', 'Scan desktop QR')}<p id="pair-scan-note" class="form-foot">Review your node URL before pairing. The QR code does not contain your wallet keys.</p><div class="field"><label for="gateway-url">HTTPS gateway URL</label><input id="gateway-url" name="endpoint" type="url" inputmode="url" autocomplete="off" autocapitalize="off" placeholder="https://your-node:39380" value="${esc(state.session?.endpoint || '')}" required></div><div class="field"><label for="native-code">Pairing code</label><input id="native-code" name="code" autocapitalize="off" autocomplete="off" maxlength="64" required></div><div id="modal-error" class="modal-error" role="alert"></div><button class="primary full">Pair this phone</button><button type="button" class="secondary full" data-action="disconnect-native">Forget node connection</button></form>`,
    );
    return;
  }
  if (desktop) {
    const result = await window.cairnDesktop.connect();
    if (result.authenticated) {
      state.session = result;
      await refresh();
    }
    return;
  }
  modal(
    'Connect your own node.',
    `<p>Enter the one-time pairing code from the node’s protected pairing file. Passwords and keys stay on this device.</p><form id="pair-form"><div class="field"><label for="pair-code">Pairing code</label><input id="pair-code" name="code" autocomplete="off" autocapitalize="off" spellcheck="false" placeholder="32-character pairing code" required maxlength="64"></div><div id="modal-error" class="modal-error" role="alert"></div><button class="primary full">Pair this device ${icon('globe')}</button></form>`,
  );
}
async function reviewSend(form) {
  if (!state.online) {
    throw new Error('Connect to your node before sending.');
  }
  if (state.node.network !== state.wallet.network) {
    throw new Error('Wallet and node networks must match.');
  }
  const destination = form.elements.destination.value,
    amount = String(grains(form.elements.amount.value));
  decodeAddress(state.wallet.network, destination);
  if (!state.unlocked) {
    const saved = { destination, amount: form.elements.amount.value };
    unlockDialog(() => {
      state.route = 'send';
      render();
      $('destination').value = saved.destination;
      $('amount').value = saved.amount;
      reviewSend($('send-form')).catch(modalError);
    });
    return;
  }
  const utxos = await paged('utxos', { address: state.wallet.address }, 'outputs');
  const reserved = await store.reserved(state.wallet.id),
    held = new Set(reserved),
    verified = [],
    seen = new Set();
  let verifiedTotal = 0n;
  const eligible = utxos.outputs
    .filter(
      (output) => output.mature && !output.reserved && !held.has(output.txid + ':' + output.index),
    )
    .sort((a, b) => (a.txid < b.txid ? -1 : a.txid > b.txid ? 1 : a.index - b.index));
  for (const output of eligible) {
    if (verifiedTotal >= BigInt(amount) + 1000n) {
      break;
    }
    const point = output.txid + ':' + output.index;
    if (seen.has(point)) {
      throw new Error('Node returned a duplicate output');
    }
    seen.add(point);
    committedOutput(output, await tx(output.txid), state.wallet.pub, state.wallet.network);
    verified.push(output);
    verifiedTotal += BigInt(output.amount);
  }
  const signed = await cryptoCall('sign', {
    outputs: verified,
    destination,
    amount,
    fee: '1000',
    reserved,
  });
  modal(
    'One last look.',
    `<div class="review-amount">${esc(coins(signed.amount))}<small class="currency"> CRN</small></div><div class="review-label">Sending on ${esc(signed.network)}</div><div class="field"><label>To this address</label><div class="address-box">${esc(signed.destination)}</div></div><div class="form-line"><span>Amount</span><strong>${esc(coins(signed.amount))} <span class="currency">CRN</span></strong></div><div class="form-line"><span>Network fee</span><strong>${esc(coins(signed.fee, 8))} <span class="currency">CRN</span></strong></div><div class="form-line"><span>Total</span><strong>${esc(coins(BigInt(signed.amount) + BigInt(signed.fee), 8))} <span class="currency">CRN</span></strong></div><div class="form-divider"></div><div class="detail-hash">Transaction ${esc(signed.txid)}</div><div id="modal-error" class="modal-error" role="alert"></div><button id="confirm-send" class="primary full">Confirm & send ${icon('send')}</button><p class="form-foot">Only confirm if the address and amount are right.</p>`,
  );
  $('confirm-send').onclick = (e) =>
    busy(e.currentTarget, async () => {
      await store.reserve(state.wallet.id, signed);
      let intent = {
        id: signed.txid,
        wallet: state.wallet.id,
        ...signed,
        state: 'broadcasting',
        created: Date.now(),
      };
      await store.put('intents', intent);
      try {
        await call('submit-tx', { raw: signed.raw });
        intent.state = 'broadcast';
        await store.put('intents', intent);
        modal(
          'Your Cairn is on its way.',
          `<div class="success-icon">${icon('check')}</div><p>Your signed payment is in the mempool, waiting for a miner. It’s not confirmed yet.</p><div class="review-amount">${esc(coins(signed.amount))}<small class="currency"> CRN</small></div><div class="detail-hash">${esc(signed.txid)}</div><button class="primary full" data-action="done-send">View activity ${icon('activity')}</button>`,
        );
      } catch (e) {
        intent.state = 'uncertain';
        await store.put('intents', intent);
        modal(
          'Let’s check that payment.',
          `<p>The node’s reply didn’t arrive. The transaction may have been accepted. Your funds remain reserved while you check.</p><div class="detail-hash">${esc(signed.txid)}</div><div class="notice">${icon('info')}${esc(errorMessage(e))}</div><button class="primary full" data-action="done-send">Check activity</button>`,
        );
      }
      await refresh();
    });
}
async function backup() {
  if (!state.wallet) {
    return createDialog();
  }
  const data = canonical(state.wallet.envelope);
  if (isNative) {
    const result = await nativeWallet.exportBackup({ data });
    if (!result.saved) {
      return;
    }
  } else if (desktop) {
    const result = await window.cairnDesktop.backup(data);
    if (!result.saved) {
      return;
    }
  } else {
    const url = URL.createObjectURL(new Blob([data], { type: 'application/json' }));
    const a = document.createElement('a');
    a.href = url;
    a.download = 'Cairn-' + state.wallet.name.replace(/[^a-z0-9]/gi, '-') + '.wallet';
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
  state.wallet.backedUpAt = Date.now();
  await store.put('wallets', state.wallet);
  render();
  toast('Encrypted backup download requested. Verify your saved file.');
}
async function install() {
  if (isNative) {
    modal(
      'Cairn Wallet for your phone.',
      `<p>Cairn Wallet · 0.3.1</p><p>Your wallet is encrypted on this phone. Payments are signed here. Export and verify an independent backup before uninstalling or clearing app data.</p><button class="secondary full" data-action="close">Got it</button>`,
    );
    return;
  }

  let pairing = null;
  let pairingError = null;
  if (desktop) {
    modal(
      'Preparing phone pairing…',
      '<p id="phone-preparing">Preparing your secure connection and a current one-time QR code.</p>',
    );
    const preparing = $('phone-preparing');
    try {
      pairing = await window.cairnDesktop.pairing();
    } catch (error) {
      pairingError = errorMessage(error);
    }
    if (!preparing?.isConnected || !$('dialog').open) {
      return;
    }
  }
  modal(
    'Cairn, in your pocket.',
    `<p>Open Cairn on your phone, choose Connect your node, then Scan desktop QR. Review the connection before pairing. Your wallet keys stay on your devices.</p>${pairing ? `<div class="qr-wrap pairing-qr"><img id="pairing-qr" width="240" height="240" alt="Private one-time Cairn node pairing QR code"></div><div class="address-box">${pairing.urls.map(esc).join('<br>')}</div><div class="pair-code">${esc(pairing.code.match(/.{1,4}/g).join(' '))}</div><p>${pairing.urls[0].includes('://localhost:') ? 'USB connection' : 'Connect your phone and this computer to the same Wi-Fi. No USB is needed.'}</p><p>One use. Expires ${new Date(pairing.expires).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}.</p>` : `<div class="notice">${icon('info')}${esc(pairingError || 'Open Cairn on your desktop and choose Set up phone to prepare a pairing QR.')} ${desktop ? '<button class="secondary" data-action="install">Retry pairing setup</button>' : ''}</div>`}<ol class="install-steps"><li>Open the installed Cairn phone app.</li><li>Connect your node → Scan desktop QR, or enter the URL and code manually.</li><li>Review the gateway and network, then tap Pair this phone.</li><li>Create a wallet or import your encrypted backup.</li></ol><div class="notice">${icon('backup')}Each device signs locally. Back up every wallet before clearing device storage.</div><button class="secondary full" data-action="close">Got it ${icon('check')}</button>`,
  );
  if (pairing) {
    try {
      await drawQR(
        pairingQR(pairing, state.node?.network || pairing.network || state.wallet?.network),
        'pairing-qr',
      );
    } catch {
      const qr = $('pairing-qr');
      if (qr) {
        qr.alt = 'Refresh phone access for a current HTTPS pairing QR.';
      }
    }
  }
}
async function detail(id) {
  const record = state.history.find((x) => x.txid === id),
    intent = (await store.all('intents')).find((x) => x.id === id);
  if (!record && !intent) {
    return;
  }
  modal(
    'Payment details',
    `<div class="review-amount">${record?.amount ? esc(coins(record.amount)) : esc(coins(intent.amount))}<small class="currency"> CRN</small></div><div class="review-label">${esc(record?.title || 'Your payment')}</div><div class="form-line"><span>Status</span><strong>${record?.confirmations ? record.confirmations + ' confirmation' + (record.confirmations === 1 ? '' : 's') : intent?.state === 'uncertain' ? 'Outcome uncertain' : 'Pending'}</strong></div><div class="form-line"><span>Network</span><strong>${esc(state.wallet.network)}</strong></div>${record?.height ? `<div class="form-line"><span>Block</span><strong>#${record.height}</strong></div>` : ''}<div class="field"><label>Transaction ID</label><div class="address-box">${esc(id)}</div></div><button class="secondary full" id="copy-tx">${icon('copy')}Copy transaction ID</button>${intent && !record?.confirmations ? `<button class="primary full" id="rebroadcast">Rebroadcast same transaction</button><p class="form-foot">Rebroadcasting keeps the same signed bytes and transaction ID.</p>` : ''}<div id="modal-error" class="modal-error" role="alert"></div>`,
  );
  $('copy-tx').onclick = () => copy(id);
  if ($('rebroadcast')) {
    $('rebroadcast').onclick = (e) =>
      busy(e.currentTarget, async () => {
        await call('submit-tx', { raw: intent.raw });
        await store.renew(intent, 'broadcast');
        toast('Transaction rebroadcast to your node.');
        $('dialog').close();
        await refresh();
      });
  }
}
async function copy(value) {
  try {
    if (isNative) {
      await nativeWallet.copy({ value });
    } else if (desktop) {
      await window.cairnDesktop.copy(value);
    } else {
      await navigator.clipboard.writeText(value);
    }
    toast('Copied to clipboard.');
  } catch {
    toast('Clipboard unavailable. Select and copy the displayed address.');
  }
}
document.addEventListener('click', async (e) => {
  const button = e.target.closest('button');
  if (!button) {
    return;
  }
  touch();
  try {
    if (button.dataset.route) {
      state.route = button.dataset.route;
      render();
      window.scrollTo(0, 0);
      return;
    }
    if (button.dataset.tx) {
      return await detail(button.dataset.tx);
    }
    switch (button.dataset.action) {
      case 'close':
        $('dialog').close();
        break;
      case 'refresh':
        await refresh();
        break;
      case 'pick-backup': {
        const selected = await nativeWallet.importBackup();
        if (!selected.cancelled) {
          nativeImportEnvelope = validateEnvelope(JSON.parse(selected.data));
          $('selected-backup').textContent = 'Encrypted backup selected';
        }
        break;
      }
      case 'disconnect-native':
        await nativeWallet.disconnect().catch(() => {});
        state.session = { authenticated: false };
        state.node = null;
        state.online = false;
        lock(false);
        break;
      case 'create':
        createDialog();
        break;
      case 'import':
        importDialog();
        break;
      case 'connect':
        await connect();
        break;
      case 'scan-address':
        await scanAddress();
        break;
      case 'scan-pair':
        await scanPairing();
        break;
      case 'lock':
        lock();
        break;
      case 'unlock':
        unlockDialog();
        break;
      case 'hide':
        state.hidden = !state.hidden;
        render();
        break;
      case 'backup':
        await backup();
        break;
      case 'install':
        await install();
        break;
      case 'wallets':
        modal(
          'Your wallets',
          `<p>A little space for each chapter.</p>${state.wallets.map((w) => `<button class="wallet-option ${w.id === state.wallet?.id ? 'selected' : ''}" data-wallet="${esc(w.id)}"><span class="wallet-avatar">${icon('wallet')}</span><span><strong>${esc(w.name)}</strong><small>${esc(w.network)} · ${esc(short(w.address))}</small></span></button>`).join('')}<div class="actions"><button class="primary" data-action="create">${icon('plus')}New wallet</button><button class="secondary" data-action="import">${icon('backup')}Import</button></div>`,
        );
        break;
      case 'copy-address':
        await copy(state.wallet.address);
        break;
      case 'share-address':
        if (isNative) {
          await nativeWallet.share({ value: state.wallet.address });
        } else if (navigator.share) {
          await navigator.share({ title: 'My Cairn address', text: state.wallet.address });
        } else {
          await copy(state.wallet.address);
        }
        break;
      case 'max':
        $('amount').value = coins(
          BigInt(state.balance?.spendable || '0') > 1000n
            ? BigInt(state.balance.spendable) - 1000n
            : 0n,
          0,
        ).replace(/,/g, '');
        $('amount').dispatchEvent(new Event('input', { bubbles: true }));
        break;
      case 'done-send':
        $('dialog').close();
        state.route = 'activity';
        render();
        break;
      case 'rename':
        modal(
          'A name that feels like you.',
          `<form id="rename-form"><div class="field"><label for="rename-name">Wallet name</label><input id="rename-name" name="name" maxlength="32" value="${esc(state.wallet.name)}" required></div><button class="primary full">Save name</button></form>`,
        );
        break;
    }
    if (button.dataset.wallet) {
      await selectWallet(state.wallets.find((w) => w.id === button.dataset.wallet));
    }
  } catch (error) {
    toast(errorMessage(error));
  }
});
document.addEventListener('submit', (e) => {
  const form = e.target;
  if (
    ![
      'create-form',
      'import-form',
      'pair-form',
      'native-pair-form',
      'send-form',
      'rename-form',
    ].includes(form.id)
  ) {
    return;
  }
  e.preventDefault();
  busy(e.submitter, async () => {
    if (form.id === 'create-form') {
      if (form.elements.password.value !== form.elements.repeat.value) {
        throw new Error('Passwords need to match.');
      }
      const password = form.elements.password.value,
        name = form.elements.name.value;
      form.elements.password.value = '';
      form.elements.repeat.value = '';
      newWorker();
      const result = await cryptoCall('create', {
        password,
        network:
          state.node?.network ||
          form.elements.network?.value ||
          state.session?.network ||
          'mainnet',
      });
      await saveWallet(result.envelope, name);
      toast('Your wallet is ready. Make an encrypted backup next.');
    } else if (form.id === 'import-form') {
      const file = isNative ? null : form.elements.backup.files[0];
      if (isNative ? !nativeImportEnvelope : !file || file.size > 4096) {
        throw new Error('Choose a Cairn .wallet backup smaller than 4 KB.');
      }
      const envelope = isNative
          ? nativeImportEnvelope
          : validateEnvelope(JSON.parse(await file.text())),
        password = form.elements.password.value;
      form.elements.password.value = '';
      newWorker();
      await cryptoCall('unlock', { envelope, password });
      await saveWallet(envelope, 'Restored wallet');
      toast('Wallet restored. Balances are scanned from your node.');
    } else if (form.id === 'native-pair-form') {
      if (pendingPairingExpiry && pendingPairingExpiry <= Date.now()) {
        throw new Error('Pairing QR expired. Refresh the desktop code and scan again.');
      }
      const code = form.elements.code.value;
      form.elements.code.value = '';
      state.session = await nativeConnection(form.elements.endpoint.value, code);
      $('dialog').close();
      await refresh();
    } else if (form.id === 'pair-form') {
      const response = await fetch('/api/connect', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: canonical({ code: form.elements.code.value }),
        credentials: 'same-origin',
      });
      const data = await response.json();
      form.elements.code.value = '';
      if (!response.ok) {
        throw new Error(data.error);
      }
      state.session = { authenticated: true, network: data.network };
      $('dialog').close();
      await refresh();
    } else if (form.id === 'send-form') {
      await reviewSend(form);
    } else {
      state.wallet.name = form.elements.name.value.trim().slice(0, 32) || 'Personal wallet';
      await store.put('wallets', state.wallet);
      $('dialog').close();
      render();
    }
  });
});
document.addEventListener('input', (e) => {
  touch();
  if (['gateway-url', 'native-code'].includes(e.target.id)) {
    pendingPairingExpiry = 0;
  }
  if (['destination', 'amount'].includes(e.target.id)) {
    state.draft[e.target.id] = e.target.value;
  }
  if (e.target.id === 'search-input') {
    state.query = e.target.value;
    const pos = e.target.selectionStart;
    render();
    $('search-input')?.focus();
    $('search-input')?.setSelectionRange(pos, pos);
  }
});
document.addEventListener('change', (e) => {
  if (e.target.id === 'appearance') {
    const saved = window.cairnAppearance.setPreference(e.target.value);
    if (!saved) {
      toast('Theme changed for this session. Device storage is unavailable.');
    }
  }
  if (e.target.id === 'activity-filter') {
    state.filter = e.target.value;
    render();
  }
});
window.addEventListener('cairn-native-lock', () => {
  if (state.unlocked) {
    lock(false);
  } else {
    document.querySelectorAll('input[type=password]').forEach((input) => (input.value = ''));
  }
});
document.documentElement.classList.toggle('native-app', isNative);
document.addEventListener('visibilitychange', () => {
  clearTimeout(background);
  if (document.hidden && state.unlocked) {
    if (isNative) {
      lock(false);
    } else {
      background = setTimeout(() => lock(false), 15000);
    }
  }
});
document.addEventListener('keydown', (e) => {
  touch();
  if ((e.ctrlKey || e.metaKey) && e.key === 'k') {
    e.preventDefault();
    state.route = 'activity';
    render();
    $('search-input')?.focus();
  }
});
window.addEventListener('online', refresh);
window.addEventListener('offline', () => {
  state.online = false;
  state.error = 'You’re offline. This is your last saved view.';
  render();
});
if ('serviceWorker' in navigator && !desktop && !isNative) {
  navigator.serviceWorker.register('./service-worker.js').catch(() => {});
}
window.addEventListener('cairn-appearance-change', () => {
  const select = $('appearance');
  if (select) {
    select.value = window.cairnAppearance.preference;
  }
});
initialise().catch((e) => {
  state.error = errorMessage(e);
  render();
});
setInterval(() => {
  if (!document.hidden && state.session?.authenticated) {
    refresh();
  }
}, 15000);
