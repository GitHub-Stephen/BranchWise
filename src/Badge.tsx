import { CircleCheck, CircleDashed, CircleHelp, CircleStop, Clock3 } from 'lucide-react'
import type { Status } from './workbench'

export const labels = {
  live: '活跃',
  quiet: '暂无动态',
  stopped: '已中断',
  done: '本轮结束',
  unknown: '未知',
  idle: '无会话',
}
const icons = {
  live: null,
  quiet: Clock3,
  stopped: CircleStop,
  done: CircleCheck,
  unknown: CircleHelp,
  idle: CircleDashed,
}
export function Badge({ status }: { status: Status | 'idle' }) {
  const Icon = icons[status]
  return (
    <span className={'status ' + status}>
      {Icon && <Icon />}
      {labels[status]}
    </span>
  )
}
