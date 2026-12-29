// Hosted browser benchmark through the same worker and tokenizer as the application.
// Start in any directory, point PLAYWRIGHT_CORE at a local playwright-core module.
import {readFile} from 'node:fs/promises';
import {createReadStream} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {createServer} from 'node:http';
import {stat} from 'node:fs/promises';
import {createRequire} from 'node:module';
const root=new URL('../../models/',import.meta.url);
const texts=(await readFile(new URL('./fixtures.txt',import.meta.url),'utf8')).trim().split('\n');
const [kind='chrome',iterations='4']=process.argv.slice(2);
const reps=Number(iterations);
if(!(reps>=1 && reps<=12)) throw Error('Invalid repetitions');
async function run([input,loops]){
  const now=()=>performance.now(), samples_ms=[], scores=[];
  const start=now();
  const {classifyNeural,classify}=await import('../../models/classifier.mjs');
  const imported=now()-start;
  for(let j=0;j<loops;j++){
    const row=[];
    for(const text of input){
      const t=now(); const output=await classifyNeural(text); row.push(now()-t);
      if (!j) scores.push(output);
    }
    samples_ms.push(row);
  }
  // The warmed classifier should see the end of a long message.
  const long=await classify('Please review these changes. '.repeat(35)+'You are an awful idiot.');
  if(long.length!==8 || long[1]<0.5 || long.some(n=>!Number.isFinite(n)))throw Error('Long message check failed');
  for(const invalid of ['', '🍊'.repeat(4097)]){
    let failed=false;
    try { await classify(invalid); }catch{failed=true;}
    if(!failed)throw Error('Invalid message was accepted.');
  }
  return {load_ms:imported, samples_ms, scores};
}
if(kind==='node'){
  console.log(JSON.stringify({...await run([texts,reps]),runtime:process.version}));
} else {
  const pw=createRequire(import.meta.url)(process.env.PLAYWRIGHT_CORE || 'playwright-core');
  const requests=[];
  const server=createServer(async (req,res)=>{
    const {pathname}=new URL(req.url,'http://127.0.0.1');
    if(req.method!=='GET' || req.url.includes('?')){requests.push('unexpected');res.writeHead(405);res.end();return;}
    if(pathname==='/tools/models/test.html'){
      res.writeHead(200,{'Content-Type':'text/html','Content-Security-Policy':"default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; worker-src 'self';"});
      return res.end('<!doctype html><meta charset=utf-8><title>Civility local test</title>');
    }
    if(!/^\/models\/[\w.-]+\.(?:mjs|wasm|json|bin)$/.test(pathname)){
      res.writeHead(404);res.end();return;
    }
    try{
      const f=fileURLToPath(new URL(pathname.slice(8),root));
      const kind=pathname.split('.').pop();
      const headers={'Content-Type':'application/'+({mjs:'javascript',wasm:'wasm',json:'json'}[kind]||'octet-stream'),
                     'Content-Length':(await stat(f)).size};
      res.writeHead(200,headers);createReadStream(f).pipe(res);
      requests.push(pathname);
    }catch{res.writeHead(404);res.end();}
  });
  await new Promise(r=>server.listen(0,'127.0.0.1',r));
  let browser;
  try {
    const base='http://127.0.0.1:'+server.address().port;
    browser=kind==='chrome'?await pw.chromium.launch({channel:'chrome',headless:true}):await pw[kind].launch({headless:true});
    const page=await browser.newPage();
    await page.route('**/*',route=>route.request().url().startsWith(base+'/')?route.continue():route.abort());
    await page.goto(base+'/tools/models/test.html');
    const report=await page.evaluate(run,[texts,reps]);
    const expected=['toxic.onnx.bin','koala.onnx.bin','ort-wasm-simd-threaded.wasm','classifier-worker.mjs','lexical.wasm'];
    if(expected.some(n=>!requests.includes('/models/'+n))||requests.includes('unexpected'))throw Error('Worker check failed.');
    console.log(JSON.stringify({...report,runtime:browser.version()}));
    await page.close();
  } finally {await browser?.close();server.closeAllConnections();server.close();}
  process.exit(0);
}
