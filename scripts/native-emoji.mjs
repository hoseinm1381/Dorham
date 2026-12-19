import sharp from 'sharp'
import { readFile, mkdir, writeFile } from 'node:fs/promises'
const data = JSON.parse(await readFile('apps/web/src/emoji-catalog.json', 'utf8'))
const out = 'apps/android/android/native/src/main/assets/emotes'
await mkdir(out, {recursive:true})
for (const item of data) {
  if (!/^[a-z0-9-]+$/.test(item.id) || !item.src.startsWith('./emojis/') || item.src.includes('..')) throw Error(item.id)
  await sharp('apps/web/public/'+item.src).resize(96,96).webp().toFile(out+'/'+item.id+'.webp')
}
await writeFile(out+'/index.json',JSON.stringify(data.map(({id,category,label,tags})=>({id,category,label,tags}))))
