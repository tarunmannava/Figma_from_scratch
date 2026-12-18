const WORKSPACE_KEY = "figma.workspace.v1";
const SHELL_KEY = "figma.shell.v1";
const IDB_NAME = "figma-from-scratch";
const IDB_STORE = "kv";

export interface ShellPersistState {
  view: "hub" | "editor";
  openTabs: string[];
  activeId: string;
}

function canUseLocalStorage(): boolean {
  try {
    const probe = "__ffs_probe__";
    globalThis.localStorage.setItem(probe, "1");
    globalThis.localStorage.removeItem(probe);
    return true;
  } catch {
    return false;
  }
}

function openDb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(IDB_NAME, 1);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(IDB_STORE)) {
        db.createObjectStore(IDB_STORE);
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error("indexedDB open failed"));
  });
}

async function idbSet(key: string, value: string): Promise<void> {
  const db = await openDb();
  await new Promise<void>((resolve, reject) => {
    const tx = db.transaction(IDB_STORE, "readwrite");
    tx.objectStore(IDB_STORE).put(value, key);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error ?? new Error("indexedDB write failed"));
  });
  db.close();
}

async function idbGet(key: string): Promise<string | null> {
  const db = await openDb();
  const value = await new Promise<string | null>((resolve, reject) => {
    const tx = db.transaction(IDB_STORE, "readonly");
    const req = tx.objectStore(IDB_STORE).get(key);
    req.onsuccess = () => {
      resolve(typeof req.result === "string" ? req.result : null);
    };
    req.onerror = () => reject(req.error ?? new Error("indexedDB read failed"));
  });
  db.close();
  return value;
}

async function writeValue(key: string, value: string): Promise<void> {
  if (canUseLocalStorage()) {
    globalThis.localStorage.setItem(key, value);
    return;
  }
  await idbSet(key, value);
}

async function readValue(key: string): Promise<string | null> {
  if (canUseLocalStorage()) {
    return globalThis.localStorage.getItem(key);
  }
  try {
    return await idbGet(key);
  } catch {
    return null;
  }
}

export async function saveWorkspaceSnapshot(snapshotJson: string): Promise<void> {
  await writeValue(WORKSPACE_KEY, snapshotJson);
}

export async function loadWorkspaceSnapshot(): Promise<string | null> {
  return readValue(WORKSPACE_KEY);
}

export async function saveShellState(state: ShellPersistState): Promise<void> {
  await writeValue(SHELL_KEY, JSON.stringify(state));
}

export async function loadShellState(): Promise<ShellPersistState | null> {
  const raw = await readValue(SHELL_KEY);
  if (!raw) {
    return null;
  }
  try {
    const parsed = JSON.parse(raw) as ShellPersistState;
    if (
      (parsed.view === "hub" || parsed.view === "editor") &&
      Array.isArray(parsed.openTabs) &&
      typeof parsed.activeId === "string"
    ) {
      return parsed;
    }
  } catch {
    return null;
  }
  return null;
}
