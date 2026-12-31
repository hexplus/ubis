// Runs the compiled program: one question in, one answer out. The program is
// made for WASI, of which it needs these six functions and nothing else: no
// files, no network, no clock.

/** `module` is a WebAssembly.Module. Every question gets a fresh instance. */
export function ask(module, question) {
  const input = new TextEncoder().encode(JSON.stringify(question));
  const output = { 1: [], 2: [] };
  let at = 0;
  let memory;
  const view = () => new DataView(memory.buffer);
  // Calls `f` with each piece of memory in a list, until it returns less than the piece holds.
  const pieces = (list, count, f) => {
    let total = 0;
    for (let i = 0; i < count; i++) {
      const [start, length] = [view().getUint32(list + 8 * i, true), view().getUint32(list + 8 * i + 4, true)];
      const done = f(new Uint8Array(memory.buffer, start, length));
      total += done;
      if (done < length) break;
    }
    return total;
  };
  const BAD_FILE = 8;
  const wasi = {
    fd_read(file, list, count, result) {
      if (file !== 0) return BAD_FILE;
      const total = pieces(list, count, (to) => {
        const part = input.subarray(at, at + to.length);
        to.set(part);
        at += part.length;
        return part.length;
      });
      view().setUint32(result, total, true);
      return 0;
    },
    fd_write(file, list, count, result) {
      if (!output[file]) return BAD_FILE;
      view().setUint32(result, pieces(list, count, (from) => output[file].push(from.slice()) && from.length), true);
      return 0;
    },
    environ_sizes_get(count, size) {
      view().setUint32(count, 0, true);
      view().setUint32(size, 0, true);
      return 0;
    },
    environ_get: () => 0,
    random_get(start, length) {
      crypto.getRandomValues(new Uint8Array(memory.buffer, start, length));
      return 0;
    },
    proc_exit(code) {
      throw new Error(`the program ended with ${code}`);
    },
  };
  const instance = new WebAssembly.Instance(module, { wasi_snapshot_preview1: wasi });
  memory = instance.exports.memory;
  const text = (file) => {
    const all = new Uint8Array(output[file].reduce((n, part) => n + part.length, 0));
    output[file].reduce((n, part) => (all.set(part, n), n + part.length), 0);
    return new TextDecoder().decode(all);
  };
  try {
    instance.exports._start();
  } catch (e) {
    throw new Error(text(2).trim() || e.message);
  }
  return JSON.parse(text(1));
}
