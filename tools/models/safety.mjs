// Optional single-model comparison on the same generated comments. No policy decision.
import {readFile} from 'node:fs/promises';
import {pathToFileURL} from 'node:url';
import {resolve} from 'node:path';
import {runtime,session,loadAsset} from '../../models/engine.mjs';
const texts=(await readFile(new URL('./fixtures.txt',import.meta.url),'utf8')).trim().split('\n');
const [folder, repeat='4']=process.argv.slice(2);
const root=pathToFileURL(resolve(folder)+'/');
const start=performance.now();
const ort=await runtime();
const net=await session(ort,
  await loadAsset(new URL('onnx/model_quantized.onnx',root),'6f809f6975a76be2a660032868268cd41e6c0f6e13ad794a18d63279ba9070ec'),
  await loadAsset(new URL('tokenizer.json',root),'aebee76d0312011b0d73b08a255d4d11d25c83e9639324870c7b916ea102e13e'));
const init=performance.now()-start;
const samples_ms=[],scores=[];
for(let i=0;i<Number(repeat);i++){
  const times=[];
  for(const text of texts){
    const t=performance.now();const [logits]=await net(text);times.push(performance.now()-t);
    if(logits.length!==16)throw Error('Unexpected label count');
    if(!i)scores.push(logits.map(x=>1/(1+Math.exp(-x))));
  }
  samples_ms.push(times);
}
console.log(JSON.stringify({samples_ms,scores,load_ms:init,runtime:process.version}));
