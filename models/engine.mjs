// Local inference only. The worker has no endpoint that accepts message text.
import {Tokenizer} from './tokenizers.mjs';
const hashes = {
  'ort-wasm-simd-threaded.wasm':'45eaee27761ad883742a8d4b8fce1538d60ce43b51adf1726fafccc59b8c1a15',
  'toxic-tokenizer.json':'d241a60d5e8f04cc1b2b3e9ef7a4921b27bf526d9f6050ab90f9267a1f9e5c66',
  'koala-tokenizer.json':'02eccb4743ef6eeb5bf1fa77bca58cf5a42094ec91852a767e3825b1617f550b',
  'toxic.onnx.bin':'6cb1e5e2208afa58e461f070e016bc2cdfe7278327a6df495c92e47bb563d302',
  'koala.onnx.bin':'f453d21e8e4dd42acf90bd8cc67e04ca1490b5987279778df65208d05e45f5c1'
};

export async function loadAsset(url, sha) {
  let bytes;
  if (url.protocol === 'file:' && globalThis.process?.versions?.node) {
    bytes = await (await import('node:fs/promises')).readFile(url);
  } else {
    const response = await fetch(url, {
      credentials:'omit', redirect:'error', referrerPolicy:'no-referrer',
      signal: AbortSignal.timeout(180000)
    });
    if (!response.ok) throw Error('Local classifier assets unavailable.');
    bytes = new Uint8Array(await response.arrayBuffer());
  }
  const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
  if (Array.from(digest, b=>b.toString(16).padStart(2,'0')).join('') !== sha) {
    throw Error('A local classifier asset failed verification.');
  }
  return bytes;
}
const asset = name => loadAsset(new URL(name,import.meta.url),hashes[name]);
const sigmoid = x => 1/(1+Math.exp(-x));
function softmax(values) {
  const top = Math.max(...values);
  const e = Array.from(values, x => Math.exp(x-top));
  const sum = e.reduce((a,b)=>a+b,0);
  return e.map(x=>x/sum);
}

export async function runtime() {
  const ort = await import('./ort.wasm.bundle.min.mjs');
  ort.env.wasm.numThreads=1;
  ort.env.wasm.proxy=false;
  ort.env.logLevel='error';
  ort.env.wasm.wasmBinary=await asset('ort-wasm-simd-threaded.wasm');
  return ort;
}

// Overlap 16 body tokens. Reinsert the model's original classifier and separator.
export function* windows(ids) {
  if (ids.length < 2) throw Error('Invalid tokenizer output.');
  for (let i=1;;i+=110) {
    const end=Math.min(i+126, ids.length-1);
    yield [ids[0],...ids.slice(i,end),ids.at(-1)];
    if(end===ids.length-1)break;
  }
}

export async function session(ort, bytes, tokens) {
  const tokenizer=new Tokenizer(JSON.parse(new TextDecoder().decode(tokens)),{});
  const model=await ort.InferenceSession.create(bytes,{executionProviders:['wasm']});
  const supported=['input_ids','attention_mask','token_type_ids'];
  if(model.inputNames.some(n=>!supported.includes(n)))throw Error('Unknown model inputs.');
  return async (text)=>{
    const result=[];
    let encoded;
    try {encoded=tokenizer.encode(text).ids;}
    finally {tokenizer.model?.clear_cache?.();}
    for(const ids of windows(encoded)){
      const feeds={};
      for(const name of model.inputNames){
        const flat=name==='input_ids'?BigInt64Array.from(ids,BigInt):
          new BigInt64Array(ids.length).fill(name==='attention_mask'?1n:0n);
        feeds[name]=new ort.Tensor('int64',flat,[1,ids.length]);
      }
      const outputs=await model.run(feeds);
      const logits=Array.from(outputs[model.outputNames[0]].data);
      for(const tensor of Object.values(outputs)) tensor.dispose();
      for(const tensor of Object.values(feeds)) tensor.dispose();
      if(!logits.every(Number.isFinite)) throw Error('Invalid local classifier output.');
      result.push(logits);
    }
    return result;
  };
}

export async function openModel(ort,name) {
  if (!['toxic','koala'].includes(name)) throw Error('Unknown classifier.');
  const [bytes,tokens] = await Promise.all([asset(name+'.onnx.bin'),asset(name+'-tokenizer.json')]);
  return session(ort,bytes,tokens);
}

// BERT's multi-label logits use independent sigmoids. Koala is one-of-nine.
export function scores(bert, koala) {
  const result=Array(8).fill(0);
  for(const logits of bert) {
    if(logits.length!==6) throw Error('Incorrect BERT label count.');
    const [toxic,severe,obscene,threat,insult,hate]=logits.map(sigmoid);
    for(const [i,v] of [obscene,insult,threat,hate,0,0,Math.max(toxic,severe),0].entries())
      result[i]=Math.max(result[i],v);
  }
  for(const logits of koala) {
    if(logits.length!==9) throw Error('Incorrect Koala label count.');
    const [h,h2,hr,,s,s3,,v,v2]=softmax(logits);
    for(const [i,value] of [0,0,h2,h+h2,v+v2,s+s3,0,hr].entries())
      result[i]=Math.min(1,Math.max(result[i],value));
  }
  return result;
}
export async function start() {
  const ort=await runtime();
  const bert=await openModel(ort,'toxic');
  const koala=await openModel(ort,'koala');
  return async text=>scores(await bert(text),await koala(text));
}
