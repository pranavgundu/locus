/**
 * Autosaved graphs too big for session storage (a few embedded pictures are enough), one per
 * open graph, in IndexedDB. `autosave.ts` decides when a graph goes here and when it is read back.
 */
const DB = "locus-drafts", STORE = "drafts";
/** A closed tab can be reopened with its session storage, so its draft is kept this long. */
const MAX_AGE_MS = 14 * 24 * 60 * 60_000;

export type Draft = { doc: string; at: number; text: string };

let connection: IDBDatabase | null = null;
let opening: Promise<IDBDatabase> | null = null;
function open(): Promise<IDBDatabase> {
  opening ??= new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open(DB, 1);
    request.onupgradeneeded = () => { request.result.createObjectStore(STORE, { keyPath: "doc" }); };
    request.onsuccess = () => {
      connection = request.result;
      // The browser can close it (cleared site data); the next write opens it again.
      connection.onclose = () => { connection = null; opening = null; };
      resolve(connection);
    };
    request.onerror = () => reject(request.error);
  }).catch((error) => { opening = null; throw error; });
  return opening;
}

function change(db: IDBDatabase, run: (store: IDBObjectStore) => void): Promise<void> {
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE, "readwrite");
    tx.oncomplete = () => resolve();
    tx.onerror = tx.onabort = () => reject(tx.error ?? new Error("draft write failed"));
    run(tx.objectStore(STORE));
    // Committed now rather than when its requests report back, which a closing page never hears.
    tx.commit?.();
  });
}

/** Store a graph. With the database already open the write is issued before this returns. */
export async function writeDraft(draft: Draft): Promise<void> {
  await change(connection ?? await open(), (store) => { store.put(draft); });
}

export async function readDraft(doc: string): Promise<Draft | null> {
  const db = await open();
  return new Promise((resolve, reject) => {
    const request = db.transaction(STORE).objectStore(STORE).get(doc);
    request.onsuccess = () => resolve((request.result as Draft | undefined) ?? null);
    request.onerror = () => reject(request.error);
  });
}

export async function dropDraft(doc: string): Promise<void> {
  await change(await open(), (store) => { store.delete(doc); });
}

/** Let go of drafts whose tab has not been seen for a while. */
export async function sweepDrafts(): Promise<void> {
  const db = await open(), before = Date.now() - MAX_AGE_MS;
  await new Promise<void>((resolve, reject) => {
    const tx = db.transaction(STORE, "readwrite");
    tx.oncomplete = () => resolve();
    tx.onerror = tx.onabort = () => reject(tx.error);
    const request = tx.objectStore(STORE).openCursor();
    request.onsuccess = () => {
      const cursor = request.result;
      if (!cursor) return;
      if ((cursor.value as Draft).at < before) cursor.delete();
      cursor.continue();
    };
  });
}
