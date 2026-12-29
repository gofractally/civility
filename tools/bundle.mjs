const {build}=await import(process.env.ESBUILD_ENTRY || 'esbuild');
import path from 'node:path';
import {fileURLToPath} from 'node:url';
const base=path.dirname(fileURLToPath(import.meta.url));
const opts={bundle:true,format:'esm',target:'es2022',minify:true,legalComments:'none',alias:{psio:path.resolve(process.env.PSIO,'js/src/index.ts')}};
await build({...opts,entryPoints:[path.join(base,'wire.mjs')],outfile:path.join(base,'../site/wire.js')});
