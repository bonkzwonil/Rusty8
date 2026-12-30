// Changed media in IndexedDB, one record per drive:
// { key, kind, unit, name, writeLock, bytes, original, savedAt }
const STORE = 'media';
let db = null;

function open() {
  return db ??= new Promise((resolve, reject) => {
    const r = indexedDB.open('pdp8', 1);
    r.onupgradeneeded = () => r.result.createObjectStore(STORE, { keyPath: 'key' });
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error);
  });
}

async function run(mode, action) {
  const tx = (await open()).transaction(STORE, mode);
  const request = action(tx.objectStore(STORE));
  tx.commit?.(); // do not wait for more, the page may be closing
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve(request.result);
    tx.onerror = tx.onabort = () => reject(tx.error);
  });
}

export const store = {
  all: () => run('readonly', s => s.getAll()),
  put: record => run('readwrite', s => s.put(record)),
  remove: key => run('readwrite', s => s.delete(key)),
};
