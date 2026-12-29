import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import {
  ChevronDown,
  Folder,
  FolderOpen,
  FolderPlus,
  GitBranch,
  GitFork,
  Layers,
  MessagesSquare,
  RefreshCw,
} from 'lucide-react'
import { Button } from './components/ui/button'
import { Detail } from './Detail'
import { UpdateNotice } from './UpdateNotice'
import {
  age,
  clock,
  filters,
  listRows,
  useWorkbench,
  type Filter,
  type ListRow,
} from './workbench'

import { Badge } from './Badge'

interface ListProps {
  projects: { id: string; name: string; rows: ListRow[] }[]
  selected?: string
  sampledAt: number
  indexAvailable: boolean
  onSelect: (id: string) => void
}

function TreeList({ projects, selected, sampledAt, indexAvailable, onSelect }: ListProps) {
  return (
    <div className="scroll tree-list">
      {projects.map((project) => (
        <section key={project.id}>
          <h3 className="project">
            <Folder />
            {project.name} <span>{project.rows.length}</span>
          </h3>
          {project.rows.map((row) => {
            const session = row.sessions[0]
            const count = row.sessions.length
            return (
              <div key={row.key} className="tree">
                <button
                  type="button"
                  className="tree-row"
                  aria-pressed={selected === row.key}
                  onClick={() => onSelect(row.key)}
                >
                  <span className="flex min-w-0 items-center gap-2">
                    <span className="truncate font-semibold" title={session?.name}>
                      {session?.name || row.branch}
                    </span>
                    {count > 1 && (
                      <span className="count" aria-label={count + ' 个会话'}>
                        <MessagesSquare />
                        {count}
                      </span>
                    )}
                  </span>
                  <Badge status={session?.status ?? (indexAvailable ? 'idle' : 'unknown')} />
                  <span className="meta" title={row.branch ? row.id : undefined}>
                    {row.repo === null ? (
                      <><MessagesSquare />独立会话</>
                    ) : (
                      <>
                        {row.branch ? <GitBranch /> : <FolderOpen />}
                        <span className="truncate">
                          {row.branch ? row.repo + ' / ' + row.branch : '项目会话 · 项目根目录'}
                        </span>
                      </>
                    )}
                  </span>
                  <span className="age">{session ? age(session.at, sampledAt) : '—'}</span>
                </button>
              </div>
            )
          })}
        </section>
      ))}
    </div>
  )
}

export function App() {
  const { data, error, busy, refresh } = useWorkbench()
  const [projectId, setProjectId] = useState('')
  const [filter, setFilter] = useState<Filter>('recent')
  const [selected, setSelected] = useState('')
  const [showDetail, setShowDetail] = useState(false)
  const [pickerError, setPickerError] = useState('')
  const [choosing, setChoosing] = useState(false)
  const projects = data?.projects ?? []
  const project = projects.find((p) => p.id === projectId)
  const scope = project ? [project] : projects
  const mode = data?.indexAvailable === false ? 'all' : filter
  const lists = scope.map((p) => ({ ...p, rows: listRows(p.rows) }))
  if (!project && data?.unassigned?.length) {
    lists.unshift({
      id: '',
      name: '未归属项目',
      rows: listRows([{ id: '', repo: null, branch: null, available: false, sessions: data.unassigned }]),
    })
  }
  const count = (key: Filter) => lists.reduce((sum, p) => sum + p.rows[key].length, 0)
  const groups = lists
    .map((p) => ({ ...p, rows: p.rows[mode] }))
    .filter((p) => p.rows.length)
  const currentGroup = groups.find((p) => p.rows.some((r) => r.key === selected)) || groups[0]
  const current = currentGroup?.rows.find((row) => row.key === selected) || currentGroup?.rows[0]
  const warnings = [
    error && (data ? '上次快照已过期 · ' : '') + error,
    pickerError,
    ...(data?.warnings ?? []),
  ].filter(Boolean)
  useEffect(() => {
    if (!current) setShowDetail(false)
    setSelected(current?.key ?? '')
  }, [current?.key])

  function changeScope(id: string, next: Filter) {
    setProjectId(id)
    setFilter(next)
    setSelected('')
    setShowDetail(false)
  }
  async function chooseProject() {
    setChoosing(true)
    setPickerError('')
    try {
      const id = await invoke<string | null>('choose_project')
      if (id) {
        await refresh()
        changeScope(id, 'all')
      }
    } catch (e) {
      setPickerError(String(e))
    } finally {
      setChoosing(false)
    }
  }
  return (
    <main className="app">
      <header className="bar">
        <div className="brand">
          <span className="logo">
            <GitFork />
          </span>
          BranchWise
        </div>
        <div className="flex-1" />
        {data && <time className="timestamp">{clock(data.sampledAt)} 更新</time>}
        <Button variant="outline" onClick={refresh} disabled={busy}>
          <RefreshCw className={busy ? 'motion-safe:animate-spin' : ''} />
          刷新
        </Button>
      </header>
      <UpdateNotice />
      {warnings.length > 0 && (
        <div role="alert" className="warning">
          {warnings.join(' · ')}
        </div>
      )}
      <div className={'columns' + (showDetail && current ? ' show-detail' : '')}>
        <section className="list" aria-label="工作树列表">
          <div className="heading">
            <h1>工作台</h1>
            <div className="flex min-w-0 items-center gap-1.5">
              <label className="picker">
                <Layers />
                <select
                  value={project?.id ?? ''}
                  aria-label="选择项目"
                  onChange={(e) => changeScope(e.target.value, filter)}
                >
                  <option value="">全部项目</option>
                  {projects.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </select>
                <ChevronDown />
              </label>
              <Button
                variant="outline"
                className="w-9 px-0"
                title="添加本地项目"
                aria-label="添加本地项目"
                onClick={chooseProject}
                disabled={choosing}
              >
                <FolderPlus />
              </Button>
            </div>
          </div>
          <nav aria-label="筛选工作树">
            {(Object.keys(filters) as Filter[]).map((key) => (
              <button
                key={key}
                aria-pressed={mode === key}
                disabled={data?.indexAvailable === false && key !== 'all'}
                onClick={() => changeScope(projectId, key)}
              >
                {filters[key]}
                <span className="number">{count(key)}</span>
              </button>
            ))}
          </nav>
          {data && current ? (
            <TreeList
              projects={groups}
              selected={current.key}
              sampledAt={data.sampledAt}
              indexAvailable={data.indexAvailable}
              onSelect={(id) => {
                setSelected(id)
                setShowDetail(true)
              }}
            />
          ) : (
            <div className="empty" role="status">
              {!data
                ? busy
                  ? '正在读取本地项目…'
                  : '暂时无法读取项目'
                : mode === 'all'
                  ? '当前范围没有工作树或会话，请添加项目目录。'
                  : mode === 'recent'
                    ? '最近 24 小时暂无会话动态'
                    : '当前没有需要关注的会话'}
              {data && mode !== 'all' && (
                <Button variant="outline" onClick={() => setFilter('all')}>
                  查看全部工作树
                </Button>
              )}
            </div>
          )}
        </section>
        {data && current ? (
          <Detail
            key={current.key}
            row={current}
            project={currentGroup.name}
            sampledAt={data.sampledAt}
            indexAvailable={data.indexAvailable}
            onBack={() => setShowDetail(false)}
          />
        ) : (
          <section className="detail empty">选择工作树查看详情</section>
        )}
      </div>
    </main>
  )
}
