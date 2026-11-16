const request = (r) =>
  new Promise((resolve, reject) => {
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error);
  });
let database;
export async function db() {
  if (!database) {
    database = new Promise((resolve, reject) => {
      const r = indexedDB.open('cairn-wallet-v1', 1);
      r.onupgradeneeded = () => {
        for (const name of ['wallets', 'settings', 'intents', 'reservations', 'snapshots']) {
          r.result.createObjectStore(name, { keyPath: 'id' });
        }
      };
      r.onsuccess = () => resolve(r.result);
      r.onerror = () => reject(r.error);
    });
  }
  return database;
}
export async function get(store, id) {
  return request((await db()).transaction(store).objectStore(store).get(id));
}
export async function all(store) {
  return request((await db()).transaction(store).objectStore(store).getAll());
}
export async function put(store, value) {
  const d = await db();
  return new Promise((resolve, reject) => {
    const tx = d.transaction(store, 'readwrite');
    tx.objectStore(store).put(value);
    tx.oncomplete = resolve;
    tx.onerror = () => reject(tx.error);
    tx.onabort = () => reject(tx.error);
  });
}
export async function reserved(wallet) {
  return (await all('reservations')).filter((x) => x.wallet === wallet).map((x) => x.point);
}
export async function reserve(wallet, signed) {
  const d = await db();
  return new Promise((resolve, reject) => {
    const tx = d.transaction(['intents', 'reservations'], 'readwrite');
    tx.objectStore('intents').add({
      id: signed.txid,
      wallet,
      ...signed,
      state: 'prepared',
      created: Date.now(),
    });
    for (const point of signed.points) {
      tx.objectStore('reservations').add({
        id: wallet + '/' + point,
        point,
        wallet,
        txid: signed.txid,
      });
    }
    tx.oncomplete = resolve;
    tx.onerror = () =>
      reject(new Error('These funds are already reserved by another send. Refresh and try again.'));
    tx.onabort = () =>
      reject(new Error('Another send reserved these funds. Refresh and try again.'));
  });
}
export async function release(intent) {
  const d = await db();
  return new Promise((resolve, reject) => {
    const tx = d.transaction(['intents', 'reservations'], 'readwrite');
    tx.objectStore('intents').put({ ...intent, state: 'confirmed' });
    for (const point of intent.points) {
      tx.objectStore('reservations').delete(intent.wallet + '/' + point);
    }
    tx.oncomplete = resolve;
    tx.onerror = () => reject(tx.error);
  });
}
export async function renew(intent, state) {
  const d = await db();
  return new Promise((resolve, reject) => {
    const tx = d.transaction(['intents', 'reservations'], 'readwrite');
    tx.objectStore('intents').put({ ...intent, state });
    for (const point of intent.points) {
      const id = intent.wallet + '/' + point,
        r = tx.objectStore('reservations').get(id);
      r.onsuccess = () => {
        if (!r.result) {
          tx.objectStore('reservations').add({ id, point, wallet: intent.wallet, txid: intent.id });
        }
      };
    }
    tx.oncomplete = resolve;
    tx.onerror = () => reject(tx.error);
  });
}
