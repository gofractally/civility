let ready;
export async function lexical(text) {
  const bytes = new TextEncoder().encode(text);
  if (bytes.length > 16384) throw new RangeError("Text chunk exceeds 16 KiB");
  const load = async () => {
    const file = new URL('./lexical.wasm', import.meta.url);
    const binary = file.protocol === 'file:' && typeof process !== 'undefined'
      ? await (await import('node:fs/promises')).readFile(file)
      : await (await fetch(file)).arrayBuffer();
    return (await WebAssembly.instantiate(binary,{})).instance.exports;
  };
  const wasm = await (ready ??= load().catch(e => {ready=undefined;throw e}));
  const ptr = wasm.input();
  new Uint8Array(wasm.memory.buffer,ptr,bytes.length).set(bytes);
  const packed = wasm.analyze(bytes.length);
  return [packed & 255,packed>>>8 & 255,0,0,0,packed>>>16 & 255,packed>>>24,0].map(x=>x/255);
}
