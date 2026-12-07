// 以 src/assets/icon.png 为唯一图标源，生成各平台打包图标与站点 favicon，
// 保证应用内 logo、安装包图标、快捷方式图标始终一致。
import { execSync } from 'node:child_process'
import { copyFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')

execSync('npx tauri icon src/assets/icon.png -o crates/jvm-tauri/icons', {
  stdio: 'inherit',
  cwd: root,
})

copyFileSync(
  join(root, 'crates', 'jvm-tauri', 'icons', '128x128@2x.png'),
  join(root, 'public', 'icon.png'),
)
console.log('已生成打包图标与 public/icon.png')
