import { invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useRef, useState } from 'react'

export interface Activity {
  at: number
  text: string
}
export type Status = 'live' | 'quiet' | 'stopped' | 'done' | 'unknown'
export interface Session {
  id: string
  name: string
  status: Status
  at: number
  recent: boolean
  note: Activity | null
  events: Activity[]
}
export interface Row {
  id: string
  repo: string
  branch: string | null
  available: boolean
  sessions: Session[]
}
export interface Project {
  id: string
  name: string
  rows: Row[]
}
interface Snapshot {
  sampledAt: number
  warnings: string[]
  projects: Project[]
  indexAvailable: boolean
}
export interface Change {
  path: string
  status: string
  added: number | null
  removed: number | null
}

export const filters = { recent: '最近工作', attention: '需关注', all: '全部工作树' }
export type Filter = keyof typeof filters
export function matches(row: Row, filter: Filter) {
  const session = row.sessions[0]
  if (filter === 'all') return true
  if (!session?.recent) return false
  return filter === 'recent' || session.status === 'quiet' || session.status === 'stopped'
}

const twoDigits = new Intl.DateTimeFormat('zh-CN', {
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  hour12: false,
})
export function clock(at: number) {
  return twoDigits.format(at * 1000)
}
export function age(at: number, now: number) {
  const diff = Math.max(0, now - at)
  if (diff < 5) return '刚刚'
  if (diff < 60) return diff + ' 秒前'
  if (diff < 3600) return Math.floor(diff / 60) + ' 分钟前'
  if (diff < 86400) return Math.floor(diff / 3600) + ' 小时前'
  return new Date(at * 1000).toLocaleDateString('zh-CN')
}

export function useWorkbench() {
  const [data, setData] = useState<Snapshot>()
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const pending = useRef(false)
  const refresh = useCallback(async () => {
    if (pending.current) return
    pending.current = true
    setBusy(true)
    try {
      const next = await invoke<Snapshot>('workbench_snapshot')
      setData(next)
      setError('')
    } catch (e) {
      setError(String(e))
    } finally {
      pending.current = false
      setBusy(false)
    }
  }, [])
  useEffect(() => {
    const tick = () => {
      if (!document.hidden) void refresh()
    }
    tick()
    const timer = setInterval(tick, 5000)
    document.addEventListener('visibilitychange', tick)
    return () => {
      clearInterval(timer)
      document.removeEventListener('visibilitychange', tick)
    }
  }, [refresh])
  return { data, error, busy, refresh }
}
