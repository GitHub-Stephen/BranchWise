import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import {
  Activity,
  ArrowLeft,
  ArrowUpRight,
  ChevronDown,
  CircleDot,
  Copy,
  FileCode2,
  Folder,
  FolderOpen,
  GitBranch,
  GitCompare,
  MessageSquareText,
  MessagesSquare,
} from 'lucide-react'
import { Button } from './components/ui/button'
import { Badge, labels } from './Badge'
import { clock, type Change, type Row, type Session } from './workbench'

function Actions({ row, session }: { row: Row; session?: Session }) {
  const [message, setMessage] = useState('')
  const [pending, setPending] = useState(false)
  async function run(action: 'copy' | 'open_thread' | 'open_worktree') {
    setMessage('')
    setPending(true)
    try {
      if (action === 'copy' && session) {
        const link = 'codex://threads/' + session.id
        try {
          await navigator.clipboard.writeText(link)
          setMessage('会话链接已复制')
        } catch {
          setMessage(link)
        }
      } else if (action === 'open_thread' && session) {
        await invoke('open_thread', { threadId: session.id })
      } else if (action === 'open_worktree') {
        await invoke('open_worktree', { treeId: row.id })
      }
    } catch (e) {
      setMessage(String(e))
    } finally {
      setPending(false)
    }
  }
  return (
    <>
      <div className="mt-4 flex flex-wrap items-center gap-2">
        {session && (
          <Button onClick={() => run('open_thread')} disabled={pending}>
            <ArrowUpRight />
            打开 Codex 会话
          </Button>
        )}
        {row.branch && (
          <Button
            variant="outline"
            onClick={() => run('open_worktree')}
            title={row.id}
            disabled={!row.available || pending}
          >
            <FolderOpen />
            打开工作树目录
          </Button>
        )}
        {session && (
          <Button
            variant="ghost"
            className="w-9 px-0"
            aria-label="复制会话链接"
            title="复制会话链接"
            onClick={() => run('copy')}
            disabled={pending}
          >
            <Copy />
          </Button>
        )}
      </div>
      {message && (
        <p role="status" className="notice select-text">
          {message}
        </p>
      )}
      {row.branch && !row.available && (
        <p className="notice">工作树目录暂不可读，请检查目录权限并刷新。</p>
      )}
    </>
  )
}

function ActivityFeed({ session, indexAvailable }: { session?: Session; indexAvailable: boolean }) {
  if (!indexAvailable) return <div className="empty">Codex 会话索引不可用</div>
  if (!session) return <div className="empty">当前工作树还没有关联的 Codex 会话。</div>
  if (session.status === 'unknown')
    return <div className="empty">无法从本地日志识别本轮状态。可打开 Codex 会话查看。</div>
  const events = session.events.filter(
    (event) => event.at !== session.note?.at || event.text !== session.note.text,
  )
  return (
    <>
      <div className="latest">
        <div className="flex items-center gap-2">
          <MessageSquareText />
          最近进展
          {session.note && <time className="ml-auto">{clock(session.note.at)}</time>}
        </div>
        <p>{session.note?.text || '暂无本轮说明'}</p>
      </div>
      {events.length > 0 && <h3>本轮动态</h3>}
      <ol className="mt-4">
        {events.map((event, index) => (
          <li className="event" key={index}>
            <CircleDot />
            <div>
              <time>{clock(event.at)}</time>
              <p>{event.text}</p>
            </div>
          </li>
        ))}
      </ol>
    </>
  )
}

function Diff({ added, removed }: { added: number; removed: number }) {
  return (
    <span className="diff">
      <span>+{added}</span> <span>−{removed}</span>
    </span>
  )
}

function GitChanges({ row, sampledAt }: { row: Row; sampledAt: number }) {
  const [items, setItems] = useState<Change[]>()
  const [error, setError] = useState('')
  useEffect(() => {
    let active = true
    if (row.available) {
      invoke<Change[]>('git_changes', { treeId: row.id })
        .then((data) => {
          if (active) {
            setItems(data)
            setError('')
          }
        })
        .catch((e) => {
          if (active) setError(String(e))
        })
    }
    return () => {
      active = false
    }
  }, [row.id, row.available, sampledAt])
  if (!row.available) return null
  if (error)
    return (
      <p className="notice" role="alert">
        {error}
      </p>
    )
  if (!items) return <div className="empty">正在读取 Git 变更…</div>
  if (!items.length) return <div className="empty">工作树干净，暂无本地改动。</div>
  const totals = items.reduce(
    (sum, item) => ({
      added: sum.added + (item.added ?? 0),
      removed: sum.removed + (item.removed ?? 0),
    }),
    { added: 0, removed: 0 },
  )
  return (
    <>
      <div className="mt-5 mb-2 flex items-center justify-between">
        <h3>{items.length} 个文件有改动</h3>
        <Diff {...totals} />
      </div>
      {items.map((file) => (
        <div className="file" key={file.path}>
          <FileCode2 />
          <span>{file.path}</span>
          <span className="muted">{file.status}</span>
          {file.added !== null && file.removed !== null ? (
            <Diff added={file.added} removed={file.removed} />
          ) : (
            <span>—</span>
          )}
        </div>
      ))}
      <p className="muted mt-4 text-xs">
        统计整棵工作树相对 HEAD 的净变更。标记为“—”的文件未计入行数。
      </p>
    </>
  )
}

interface DetailProps {
  row: Row
  project: string
  sampledAt: number
  indexAvailable: boolean
  onBack: () => void
}
export function Detail({ row, project, sampledAt, indexAvailable, onBack }: DetailProps) {
  const [thread, setThread] = useState('')
  const [git, setGit] = useState(false)
  const session = row.sessions.find((s) => s.id === thread) || row.sessions[0]
  useEffect(() => {
    setThread(session?.id ?? '')
  }, [session?.id])
  return (
    <section className="detail scroll" aria-label="工作树详情">
      <button className="back" onClick={onBack}>
        <ArrowLeft />
        返回工作台
      </button>
      <div className="meta">
        <Folder />
        {project}
        {row.repo && project !== row.repo && ' / ' + row.repo}
      </div>
      <div className="title-line">
        <h2>{session?.name || row.branch}</h2>
        <Badge status={session?.status ?? (indexAvailable ? 'idle' : 'unknown')} />
      </div>
      {row.repo && (
        <div className="meta" title={row.branch ? row.id : undefined}>
          {row.branch ? <GitBranch /> : <FolderOpen />}
          {row.branch || '项目根目录'}
        </div>
      )}
      {row.sessions.length > 1 && (
        <label className="picker mt-4">
          <MessagesSquare />
          <select
            value={session.id}
            aria-label="切换 Codex 会话"
            onChange={(e) => {
              setThread(e.target.value)
              setGit(false)
            }}
          >
            {row.sessions.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name} · {labels[s.status]}
              </option>
            ))}
          </select>
          <ChevronDown />
        </label>
      )}
      {session && !session.recent && (
        <p className="muted mt-3 text-xs">
          最近一条历史会话 · {new Date(session.at * 1000).toLocaleString('zh-CN')}
        </p>
      )}
      <Actions key={session?.id} row={row} session={session} />
      <nav aria-label="详情类型">
        <button aria-pressed={!git} onClick={() => setGit(false)}>
          <Activity />
          会话动态
        </button>
        {row.branch && (
          <button aria-pressed={git} onClick={() => setGit(true)}>
            <GitCompare />
            Git 变更
          </button>
        )}
      </nav>
      {git ? (
        <GitChanges row={row} sampledAt={sampledAt} />
      ) : (
        <ActivityFeed session={session} indexAvailable={indexAvailable} />
      )}
    </section>
  )
}
