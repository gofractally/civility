// Single worker or serialized worker-local session. Neither text nor results are cached.
let tasks=0, tail=Promise.resolve(), worker, local;
function onDevice(text) {
  if (!local) local = import('./engine.mjs').then(m=>m.start()).catch(e=>{local=null;throw e;});
  return local.then(run=>run(text));
}

function inference(text){
  if(typeof document === 'undefined' || typeof Worker==='undefined')return onDevice(text);
  try{worker??=new Worker(new URL('./classifier-worker.mjs',import.meta.url),{type:'module'});}
  catch{return onDevice(text);}
  return new Promise((resolve,reject)=>{
    const fail=()=>{
      worker.terminate();worker=null; clearTimeout(timer);
      reject(Error('Text inspection unavailable.'));
    };
    const timer=setTimeout(fail,240000);
    worker.onerror=fail;
    worker.onmessageerror=fail;
    worker.onmessage=({data})=>{
      clearTimeout(timer);
      if(data instanceof Float32Array && data.length===8 && data.every(n=>Number.isFinite(n)&&n>=0&&n<=1))
        resolve(Array.from(data));
      else reject(Error('No valid local classification.'));
    };
    worker.postMessage(text);
  });
}

function validate(text){
  if (typeof text!=='string'||!text.trim()||text.length>16384||new TextEncoder().encode(text).length>16384)
    throw Error('Choose nonempty text up to 16 KiB.');
}

export async function classifyNeural(text){
  validate(text);
  if(tasks>=32)throw Error('Too many pending text checks.');
  tasks++;
  const next=tail.then(()=>inference(text));
  tail=next.catch(()=>{});
  try{return await next;}
  finally{tasks--;}
}

export async function classify(text){
  validate(text);
  const {lexical}=await import('./lexical.mjs');
  const [neural,words]=await Promise.all([classifyNeural(text),lexical(text)]);
  if(words.length!==8||!words.every(n=>Number.isFinite(n)&&n>=0&&n<=1))
    throw Error('No valid local lexical result.');
  return neural.map((n,i)=>Math.max(n,words[i]));
}
