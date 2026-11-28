/** Export the PNG fallback from the same canonical SVG used by the UI. */
import { chromium } from 'playwright-core';
import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..');
const source=path.join(root,'public/icons/app.svg');
const destination=process.argv[2]?path.resolve(process.argv[2]):path.join(root,'public/app-icon.png');
const svg=await fs.readFile(source,'utf8');
let browser;
try{
 try{browser=await chromium.launch({channel:'msedge',headless:true});}catch{browser=await chromium.launch({channel:'chrome',headless:true});}
 const page=await browser.newPage({viewport:{width:1024,height:1024},deviceScaleFactor:1});
 await page.setContent('<style>html,body{margin:0;width:100%;height:100%;background:transparent}svg{display:block;width:100%;height:100%}</style>'+svg);
 await page.screenshot({path:destination,omitBackground:true});
 console.log('Exported '+path.relative(root,destination)+' from public/icons/app.svg');
}finally{await browser?.close();}
