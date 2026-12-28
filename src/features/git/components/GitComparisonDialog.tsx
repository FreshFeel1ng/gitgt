import { useCallback, useState } from 'react'
import { useT } from '../i18n'
import {
  comparisonApi,
  comparisonPageSize,
  type GitCompareTarget,
  type GitComparison,
  type GitComparisonPage,
} from '../lib/gitComparison'
import { useGitRead } from '../lib/useGitRead'
import { useBranchPages } from '../lib/useBranchPages'
import { api } from '../lib/ipc'
import { isImagePath } from '../lib/gitImages'
import { budget, lightMemory } from '../lib/memoryBudget'
import { GitToolDialog } from './GitToolDialog'
import { GitCommitPicker } from './GitCommitPicker'
import { GitGraphFiles } from './GitGraphFiles'
import { GitPatchPreview } from './GitPatchPreview'
import GitImagePreview from './GitImagePreview'
import { GitFilePreviewTitle } from './GitFilePreviewTitle'
import { GitCommitRangeMenu } from './GitTrackingBadges'
import { Icon } from './Icon'
import { Picker } from './Picker'
import { SettingsChoices, settingsInput, settingsPicker } from './SettingsControls'
import { VirtualList } from './VirtualList'

type Side = keyof GitComparison
type Choice = 'branch' | 'tag' | 'commit'
const iconButton =
  'flex h-7 w-7 shrink-0 items-center justify-center rounded text-muted transition-colors duration-fast hover:text-fg hover:bg-hover disabled:opacity-40'
const statusTone = (pending: boolean, error?: string) =>
  error ? 'text-danger' : pending ? 'git-motion-pending text-muted' : 'text-muted'
const nameOf = (ref: GitCompareTarget) =>
  ref.kind === 'worktree' ? '' : ref.kind === 'commit' ? ref.name.slice(0, 10) : ref.name

export default function GitComparisonDialog({
  root,
  initial,
  onClose,
}: {
  root: string
  initial: GitComparison
  onClose: () => void
}) {
  const t = useT()
  const [pair, setPair] = useState(initial)
  const [picker, setPicker] = useState<{ side: Side; kind: Choice } | null>(null)
  const [split, setSplit] = useState<'unified' | 'split'>('unified')
  const [cursor, setCursor] = useState({ offset: 0, snapshot: '' })
  const reset = (next: GitComparison) => {
    setPair(next)
    setCursor({ offset: 0, snapshot: '' })
  }
  const pick = (side: Side, value: GitCompareTarget) => {
    setPicker(null)
    reset({ ...pair, [side]: value })
  }
  const result = useGitRead(
    useCallback(
      (id: string) => comparisonApi.files(root, id, pair, cursor.offset, cursor.snapshot),
      [root, pair, cursor],
    ),
  )
  const page = result?.data
  const controls = (side: Side) => {
    const value = pair[side]
    const kind = value.kind === 'local' || value.kind === 'remote' ? 'branch' : value.kind
    const options = [
      { id: 'branch', label: t('git.graph.branchLabel') },
      { id: 'tag', label: t('git.graph.tagLabel') },
      { id: 'commit', label: t('git.graph.commitLabel') },
      ...(pair[side === 'from' ? 'to' : 'from'].kind === 'worktree'
        ? []
        : [{ id: 'worktree', label: t('diff.worktree') }]),
    ]
    const label = options.find((option) => option.id === kind)!.label
    const name = value.kind === 'worktree' ? label : value.name
    const type = value.kind === 'remote' ? t('git.repo.typeRemote') : label
    const description = t(side === 'from' ? 'git.compare.from' : 'git.compare.to', {
      name: value.kind === 'worktree' ? label : `${type} · ${name}`,
    })
    return (
      <Picker
        label={description}
        value=""
        options={options}
        onPick={(kind) =>
          kind === 'worktree' ? pick(side, { kind }) : setPicker({ side, kind: kind as Choice })
        }
        className={`${settingsPicker} flex-1`}
        trigger={
          <>
            {value.kind !== 'worktree' && (
              <span className="shrink-0 text-xs text-muted">{type}</span>
            )}
            <span className="min-w-0 flex-1 truncate text-left" title={name}>
              {nameOf(value) || name}
            </span>
            <Icon name="chevron-down" size={11} />
          </>
        }
      />
    )
  }
  const pageButton = (next: boolean) => {
    const label = t(next ? 'git.tracking.next' : 'git.graph.previousPage')
    return (
      <button
        className={iconButton}
        title={label}
        aria-label={label}
        disabled={!page || (next ? !page.hasMore : !cursor.offset)}
        onClick={() =>
          page &&
          setCursor({
            snapshot: page.snapshot,
            offset: cursor.offset + (next ? comparisonPageSize : -comparisonPageSize),
          })
        }
      >
        <Icon name={next ? 'chevron-right' : 'chevron-left'} size={13} />
      </button>
    )
  }
  return (
    <div
      className="git-workspace fixed inset-0 z-[75]"
      onMouseDown={(event) => event.stopPropagation()}
    >
      <div inert={!!picker || undefined}>
        <GitToolDialog
          title={t('diff.compare')}
          wide
          fill
          scroll={false}
          onClose={onClose}
          footer={
            page &&
            (page.hasMore || cursor.offset > 0) && (
              <div className="mr-auto flex items-center gap-2 text-xs">
                {pageButton(false)}
                {cursor.offset + 1}–{cursor.offset + page.files.length} / {page.total}
                {pageButton(true)}
              </div>
            )
          }
        >
          <div className="flex shrink-0 items-center gap-2">
            {controls('from')}
            <button
              className={iconButton}
              aria-label={t('git.compare.swap')}
              title={t('git.compare.swap')}
              onClick={() => reset({ from: pair.to, to: pair.from })}
            >
              <Icon name="replace" size={16} />
            </button>
            {controls('to')}
            <button
              className={iconButton}
              aria-label={t('git.refreshTip')}
              title={t('git.refreshTip')}
              onClick={() => reset(pair)}
            >
              <Icon name="refresh" size={14} />
            </button>
          </div>
          {page ? (
            <ComparisonResult
              page={page}
              root={root}
              pair={pair}
              split={split}
              setSplit={setSplit}
              onClose={onClose}
            />
          ) : (
            <p role="status" className={statusTone(!result, result?.error)}>
              {result?.error || t('diff.loading')}
            </p>
          )}
        </GitToolDialog>
      </div>
      {picker &&
        (picker.kind === 'commit' ? (
          <GitCommitPicker
            root={root}
            onPick={(commit) => pick(picker.side, { kind: 'commit', name: commit.sha })}
            onClose={() => setPicker(null)}
          />
        ) : (
          <ReferencePicker
            root={root}
            tags={picker.kind === 'tag'}
            onPick={(target) => pick(picker.side, target)}
            onClose={() => setPicker(null)}
          />
        ))}
    </div>
  )
}

function ReferencePicker({
  root,
  tags,
  onPick,
  onClose,
}: {
  root: string
  tags: boolean
  onPick: (target: GitCompareTarget) => void
  onClose: () => void
}) {
  const t = useT()
  const [search, setSearch] = useState('')
  const [offset, setOffset] = useState(0)
  const branches = useBranchPages(root, search, false, !tags)
  const limit = budget.gitGraphPage()
  const loadTags = useCallback(
    (id: string) => api.gitTagPage(root, id, offset, limit, search, 'local', lightMemory()),
    [root, offset, limit, search],
  )
  const page = useGitRead(tags ? loadTags : null, search ? 160 : 0)
  const refs: Exclude<GitCompareTarget, { kind: 'worktree' }>[] = tags
    ? (page?.data?.tags
        .filter((tag) => tag.commit)
        .map((tag) => ({ kind: 'tag', name: tag.name })) ?? [])
    : (branches.data?.branches ?? [])
  const label = t(tags ? 'git.tags.search' : 'branch.searchPlaceholder')
  const loading = tags ? !page : branches.loading
  return (
    <GitToolDialog
      title={t(tags ? 'git.graph.tagLabel' : 'git.graph.branchLabel')}
      onClose={onClose}
      size="list"
      scroll={false}
      footer={
        tags &&
        (offset > 0 || page?.data?.hasMore) && (
          <div className="mr-auto flex gap-2">
            <button
              disabled={loading || !offset}
              aria-label={t('git.graph.previousPage')}
              title={t('git.graph.previousPage')}
              className={iconButton}
              onClick={() => setOffset(offset - limit)}
            >
              <Icon name="chevron-left" size={12} />
            </button>
            <button
              disabled={loading || !page?.data?.hasMore}
              aria-label={t('git.tracking.next')}
              title={t('git.tracking.next')}
              className={iconButton}
              onClick={() => setOffset(offset + limit)}
            >
              <Icon name="chevron-right" size={12} />
            </button>
          </div>
        )
      }
    >
      <input
        className={`${settingsInput} shrink-0`}
        value={search}
        placeholder={label}
        aria-label={label}
        onChange={(event) => {
          setSearch(event.target.value)
          setOffset(0)
        }}
      />
      {!refs.length ? (
        <p className={statusTone(loading, page?.error)}>
          {page?.error ||
            (loading ? t('git.loading') : t(tags ? 'git.tags.empty' : 'branch.noMatch'))}
        </p>
      ) : (
        <VirtualList
          count={refs.length}
          rowHeight={28}
          fill
          removedRows={branches.removed}
          prependedRows={branches.prepended}
          onStart={tags ? undefined : branches.loadPrevious}
          onEnd={tags ? undefined : branches.loadMore}
        >
          {(index) => {
            const { kind, name } = refs[index]
            return (
              <button
                className="flex h-full w-full items-center gap-2 rounded px-2 text-left transition-colors duration-fast hover:bg-hover"
                title={name}
                onClick={() => onPick({ kind, name })}
              >
                {!tags && (
                  <span className="shrink-0 text-muted">
                    {t(kind === 'remote' ? 'git.repo.typeRemote' : 'git.repo.typeLocal')}
                  </span>
                )}
                <span className="truncate">{name}</span>
              </button>
            )
          }}
        </VirtualList>
      )}
    </GitToolDialog>
  )
}
function ComparisonResult({
  root,
  pair,
  page,
  split,
  setSplit,
  onClose,
}: {
  root: string
  pair: GitComparison
  page: GitComparisonPage
  split: 'split' | 'unified'
  setSplit: (mode: 'split' | 'unified') => void
  onClose: () => void
}) {
  const t = useT()
  const [path, setPath] = useState(page.files[0]?.path)
  const [range, setRange] = useState<{ side: Side; anchor: HTMLButtonElement } | null>(null)
  const file = page.files.find((item) => item.path === path)
  const image = !!path && isImagePath(path)
  const load = useCallback(
    (id: string) => comparisonApi.diff(root, id, page.resolved, path),
    [root, page.resolved, path],
  )
  const result = useGitRead(path && !image ? load : null)
  const diff = result?.data
  const commits = useCallback(
    (id: string, offset: number) =>
      comparisonApi.commits(root, id, page.resolved, range!.side, offset),
    [root, page.resolved, range],
  )
  const names = (side: Side): [string, string] =>
    side === 'from' ? [nameOf(pair.from), nameOf(pair.to)] : [nameOf(pair.to), nameOf(pair.from)]
  const count = (side: Side, n: number | null) => {
    if (!n) return null
    const [source, target] = names(side)
    const label = t('git.tracking.exclusive', { source, target })
    return (
      <button
        className="min-w-0 truncate rounded px-2 py-1 text-accent transition-colors duration-fast hover:bg-hover"
        aria-label={label}
        title={label}
        aria-haspopup="menu"
        aria-expanded={range?.side === side}
        onClick={(event) =>
          setRange(range?.side === side ? null : { side, anchor: event.currentTarget })
        }
      >
        {source} · {n}
      </button>
    )
  }
  const tracked = page.files.filter((file) => file.status !== '??')
  const untracked = page.files.filter((file) => file.status === '??')
  const files = (items: typeof tracked) => (
    <GitGraphFiles files={items} tree={false} readOnly selected={path} onSelect={setPath} />
  )
  return (
    <>
      <div className="git-motion-enter flex shrink-0 items-center gap-2">
        <span className="shrink-0">{t('git.compare.files', { count: page.total })}</span>
        <span title={t('git.compare.stats')} className="mr-auto flex gap-2 tabular-nums">
          <span className="text-success">+{page.added}</span>
          <span className="text-danger">−{page.deleted}</span>
        </span>
        {count('from', page.fromOnly)}
        {count('to', page.toOnly)}
      </div>
      {range && (
        <GitCommitRangeMenu
          root={root}
          read={commits}
          names={() => names(range.side)}
          anchor={range.anchor}
          focus
          onClose={() => {
            range.anchor.focus({ preventScroll: true })
            setRange(null)
          }}
          onJump={onClose}
        />
      )}
      {!page.total ? (
        <div role="status" className="flex flex-1 items-center justify-center text-muted">
          {t('git.compare.same')}
        </div>
      ) : (
        <div className="git-motion-enter flex min-h-0 flex-1 overflow-hidden rounded border border-line">
          <div className="flex min-h-0 w-[30%] min-w-0 flex-col border-r border-line py-1">
            {tracked.length > 0 && files(tracked)}
            {untracked.length > 0 && (
              <>
                <div className="border-y border-line-soft px-2 py-1 text-muted">
                  {t('git.section.untracked')}
                </div>
                {files(untracked)}
              </>
            )}
          </div>
          <div className="flex min-w-0 flex-1 flex-col">
            <div className="flex h-10 shrink-0 items-center gap-2 border-b border-line px-2">
              <GitFilePreviewTitle file={file} />
              {!image && (
                <SettingsChoices
                  label={t('diff.view')}
                  value={split}
                  onChange={setSplit}
                  options={[
                    { value: 'unified', label: t('diff.unified') },
                    { value: 'split', label: t('diff.split') },
                  ]}
                />
              )}
            </div>
            {image ? (
              <GitImagePreview key={path} root={root} rel={path} comparison={page.resolved} />
            ) : !diff || diff.binary ? (
              <div role="status" className={`p-4 ${statusTone(!result, result?.error)}`}>
                {result?.error || t(diff?.binary ? 'diff.binary' : 'diff.loading')}
              </div>
            ) : (
              <GitPatchPreview
                key={path}
                patch={diff.patch}
                skipped={diff.truncated}
                split={split === 'split'}
              />
            )}
          </div>
        </div>
      )}
    </>
  )
}
