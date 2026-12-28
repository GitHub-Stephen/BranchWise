import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { ArrowUpRight, X } from 'lucide-react'
import { version } from '../package.json'
import { Button } from './components/ui/button'

const latest = 'https://api.github.com/repos/GitHub-Stephen/BranchWise/releases/latest'
const current = version.split('.').map(Number)

function isNewer(tag: unknown): tag is string {
  if (typeof tag !== 'string' || !/^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(tag)) return false
  const parts = tag.slice(1).split('.').map(Number)
  if (!parts.every(Number.isSafeInteger)) return false
  const index = parts.findIndex((part, i) => part !== current[i])
  return index !== -1 && parts[index] > current[index]
}

export function UpdateNotice() {
  const [tag, setTag] = useState('')
  const [failed, setFailed] = useState(false)

  useEffect(() => {
    let request: AbortController | undefined
    async function check() {
      const controller = new AbortController()
      request = controller
      const timeout = window.setTimeout(() => controller.abort(), 8000)
      try {
        const response = await fetch(latest, {
          signal: controller.signal,
          credentials: 'omit',
          referrerPolicy: 'no-referrer',
          redirect: 'error',
          cache: 'no-store',
        })
        if (!response.ok) return
        const release = await response.json()
        if (controller.signal.aborted || release.draft !== false || release.prerelease !== false) return
        setTag(isNewer(release.tag_name) ? release.tag_name : '')
        setFailed(false)
      } catch {
        // A failed update check must not interrupt local monitoring.
      } finally {
        window.clearTimeout(timeout)
      }
    }
    void check()
    const interval = window.setInterval(check, 24 * 60 * 60 * 1000)
    return () => {
      window.clearInterval(interval)
      request?.abort()
    }
  }, [])

  if (!tag) return null
  return (
    <aside className="update-notice" aria-live="polite">
      <span className="flex-1">发现新版本 <strong>{tag}</strong></span>
      <Button onClick={() => invoke('open_releases').then(() => setFailed(false), () => setFailed(true))}>
        前往下载 <ArrowUpRight />
      </Button>
      <Button variant="ghost" onClick={() => setTag('')} title="稍后提醒">
        <X /> 稍后
      </Button>
      {failed && (
        <span className="w-full select-text">
          请在浏览器打开 https://github.com/GitHub-Stephen/BranchWise/releases/latest
        </span>
      )}
    </aside>
  )
}
