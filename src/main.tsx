import { createRoot } from 'react-dom/client'
import { isTauri } from '@tauri-apps/api/core'
import { App } from './App'
import './style.css'

createRoot(document.getElementById('root')!).render(
  isTauri() ? (
    <App />
  ) : (
    <main className="empty">请在终端运行 pnpm tauri dev，使用桌面窗口访问本地工作台。</main>
  ),
)
