import { useCallback, useEffect, useRef, useState } from 'react'
import { useT } from '../i18n'
import { absoluteTime, shortSha } from '../lib/format'
import { jumpToGitCommit } from '../lib/gitGraphState'
import { api, type GitBranch, type GitTrackingDirection, type GitTrackingPage } from '../lib/ipc'
import { useGitRead } from '../lib/useGitRead'
import { ContextMenu, type MenuItem } from './ContextMenu'

type Target = {
  direction: GitTrackingDirection
  anchor: HTMLButtonElement
  focus: boolean
}

export function GitTrackingBadges({
  root,
  branch,
}: {
  root: string
  branch: Pick<GitBranch, 'name' | 'ahead' | 'behind'>
}) {
  const t = useT()
  const [target, setTarget] = useState<Target | null>(null)
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  const clear = () => clearTimeout(timer.current)
  useEffect(() => clear, [])
  const read = useCallback(
    (id: string, offset: number, snapshot: string) =>
      api.gitTrackingCommits(root, id, branch.name, target!.direction, offset, snapshot),
    [root, branch.name, target?.direction],
  )
  const close = () => {
    clear()
    if (target && document.activeElement?.closest('[data-context-menu]'))
      target.anchor.focus({ preventScroll: true })
    setTarget(null)
  }
  return (
    <span
      className="inline-flex shrink-0 items-center gap-2"
      onMouseEnter={clear}
      onMouseLeave={() => {
        clear()
        if (target && !target.focus) timer.current = setTimeout(close, 220)
      }}
    >
      {(['ahead', 'behind'] as const).map((direction) => {
        const count = branch[direction]
        if (!count) return null
        const open = target?.direction === direction
        const label = t(direction === 'ahead' ? 'git.tracking.ahead' : 'git.tracking.behind', {
          branch: branch.name,
          count,
        })
        return (
          <button
            key={direction}
            data-tracking={direction}
            title={open ? undefined : label}
            aria-label={label}
            aria-haspopup="menu"
            aria-expanded={open}
            className={`git-tracking-badge git-tracking-${direction} inline-flex items-center rounded px-1 tabular-nums gap-0.5 border text-2xs transition-colors duration-fast`}
            onMouseEnter={(event) => {
              clear()
              if (open || target?.focus) return
              const anchor = event.currentTarget
              timer.current = setTimeout(
                () => {
                  if (
                    !anchor.isConnected ||
                    document.querySelector('[data-git-dialog]') ||
                    (!target && document.querySelector('[data-context-menu]'))
                  )
                    return
                  setTarget({ direction, anchor, focus: false })
                },
                target ? 100 : 260,
              )
            }}
            onClick={(event) => {
              clear()
              if (open && target.focus) close()
              else setTarget({ direction, anchor: event.currentTarget, focus: true })
            }}
          >
            <span className="git-tracking-arrow" aria-hidden="true">
              {direction === 'ahead' ? '↑' : '↓'}
            </span>
            {count}
          </button>
        )
      })}
      {target && (
        <GitCommitRangeMenu
          key={target.direction}
          root={root}
          anchor={target.anchor}
          focus={target.focus}
          read={read}
          names={(upstream) =>
            target.direction === 'ahead' ? [branch.name, upstream] : [upstream, branch.name]
          }
          onClose={close}
        />
      )}
    </span>
  )
}

export function GitCommitRangeMenu({
  root,
  names,
  anchor,
  focus,
  read,
  onJump,
  onClose,
}: Omit<Target, 'direction'> & {
  root: string
  names: (upstream: string) => [string, string]
  read: (
    id: string,
    offset: number,
    snapshot: string,
  ) => Promise<
    Pick<GitTrackingPage, 'hasMore' | 'commits'> &
      Partial<Pick<GitTrackingPage, 'upstream' | 'snapshot'>>
  >
  onJump?: () => void
  onClose: () => void
}) {
  const t = useT()
  const [cursor, setCursor] = useState({ offset: 0, snapshot: '', size: 0 })
  const result = useGitRead(
    useCallback((id: string) => read(id, cursor.offset, cursor.snapshot), [read, cursor]),
  )
  const page = result?.data,
    error = result?.error
  const items: MenuItem[] = []
  let heading: string | undefined
  if (page) {
    const [source, target] = names(page.upstream ?? '')
    heading = t('git.tracking.exclusive', { source, target })
    const size = cursor.size || page.commits.length
    const move = (offset: number) => {
      setCursor({ offset, size, snapshot: page.snapshot ?? '' })
    }
    if (cursor.offset)
      items.push({
        label: t('git.graph.previous'),
        keepOpen: true,
        onClick: () => move(cursor.offset - size),
      })
    for (const commit of page.commits) {
      items.push({
        label: commit.subject || shortSha(commit.sha),
        description: [shortSha(commit.sha), commit.author, absoluteTime(commit.time)]
          .filter(Boolean)
          .join(' · '),
        onClick: () => {
          onJump?.()
          jumpToGitCommit(root, commit.sha)
        },
      })
    }
    if (page.hasMore)
      items.push({
        label: t('git.tracking.next'),
        keepOpen: true,
        onClick: () => move(cursor.offset + size),
      })
  }
  if (error) {
    items.push({
      label: t('common.retry'),
      description: error,
      keepOpen: true,
      onClick: () => {
        setCursor({ offset: 0, snapshot: '', size: 0 })
      },
    })
  }
  if (!items.length)
    items.push({
      label: t(page ? 'git.graph.empty' : 'git.graph.loading'),
      disabled: true,
      onClick: () => {},
    })
  return (
    <ContextMenu
      x={0}
      y={0}
      anchor={anchor}
      heading={heading}
      items={items}
      width={390}
      maxHeight={360}
      tooltipOnOverflowOnly
      focusFirstOnOpen={focus && !!(page || error)}
      onClose={onClose}
    />
  )
}
