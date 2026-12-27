type ReadIcon = (path: string) => Promise<string | null>;

interface IconEntry {
  revision: number;
  result: Promise<string | null>;
  length: number;
}

// A single large source image can yield several MB of base64 on Windows.
const MAX_ENTRIES = 128;
const MAX_CHARACTERS = 8 * 1024 * 1024;
const MAX_READS = 4;

export function createIconLoader(read: ReadIcon) {
  const cache = new Map<string, IconEntry>();
  const waiting: Array<() => void> = [];
  let characters = 0;
  let active = 0;

  function remove(path: string) {
    const entry = cache.get(path);
    if (entry) characters -= entry.length;
    cache.delete(path);
  }

  function trim() {
    while (cache.size > MAX_ENTRIES || characters > MAX_CHARACTERS) {
      const oldest = cache.keys().next();
      if (oldest.done) break;
      remove(oldest.value);
    }
  }

  async function load(path: string, revision: number): Promise<string | null> {
    if (active >= MAX_READS) {
      await new Promise<void>((resume) => waiting.push(resume));
    } else {
      active++;
    }
    try {
      const entry = cache.get(path);
      if (entry?.revision !== revision) return null;
      const value = await read(path);
      if (cache.get(path) === entry) {
        entry.length = value?.length ?? 0;
        characters += entry.length;
        trim();
      }
      return value;
    } catch {
      // A failed read may be transient. Only cache successful lookups, including null.
      if (cache.get(path)?.revision === revision) remove(path);
      return null;
    } finally {
      const next = waiting.shift();
      if (next) next();
      else active--;
    }
  }

  return (path: string, revision: number) => {
    const cached = cache.get(path);
    if (cached?.revision === revision) {
      cache.delete(path);
      cache.set(path, cached);
      return cached.result;
    }
    remove(path);
    const result = Promise.resolve().then(() => load(path, revision));
    cache.set(path, { revision, result, length: 0 });
    trim();
    return result;
  };
}
