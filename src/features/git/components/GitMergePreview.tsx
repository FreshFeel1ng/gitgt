import { useCallback, useState } from 'react'
import { useT } from '../i18n'
import { api, type GitBranchTarget } from '../lib/ipc'
import { useGitRead } from '../lib/useGitRead'
import { useGit } from '../store/git'
import { Icon } from './Icon'

type Props = {
  root: string
  kind: GitBranchTarget['kind'] | 'commit'
  name: string
}

export function GitMergePreview({ root, kind, name }: Props) {
  const head = useGit((s) => s.statuses[root]?.head)
  const branches = useGit((s) => (kind === 'commit' ? undefined : s.branches[root]?.branches))
  const tip = branches?.find((b) => b.name === name && b.kind === kind)?.sha
  return (
    <Prediction
      key={`${root}:${kind}:${name}:${head}:${tip}`}
      root={root}
      kind={kind}
      name={name}
    />
  )
}

function Prediction({ root, kind, name }: Props) {
  const t = useT()
  const [expanded, setExpanded] = useState(false)
  const prediction = useGitRead(
    useCallback((id: string) => api.gitMergePreview(root, id, kind, name), [root, kind, name]),
    0,
    'merge-preview',
  )
  const result = prediction?.data

  if (result?.kind === 'conflicts') {
    const { count, paths } = result
    return (
      <div className="git-motion-enter min-w-0 text-xs text-warning" role="status">
        <button
          className="flex min-h-5 max-w-full items-center gap-1 text-left"
          type="button"
          aria-expanded={expanded}
          onClick={() => setExpanded(!expanded)}
        >
          <Icon
            name="chevron-right"
            size={13}
            className={`git-motion-turn ${expanded ? 'rotate-90' : ''}`}
          />
          {t('git.mergePreview.conflicts', { count })}
        </button>
        {expanded && (
          <ul className="git-motion-enter mt-1 max-h-24 select-text overflow-auto pl-4 text-fg">
            {paths.map((path, index) => (
              <li key={index} className="truncate" title={path}>
                {path}
              </li>
            ))}
            {paths.length < count && <li className="text-muted">+{count - paths.length}</li>}
          </ul>
        )}
      </div>
    )
  }

  const status = result?.kind ?? (prediction?.error ? 'unavailable' : 'checking')
  const tone =
    status === 'checking' || status === 'unavailable'
      ? 'text-muted'
      : status === 'fastForwardOnly'
        ? 'text-warning'
        : 'text-success'
  return (
    <p
      role="status"
      className={`flex min-h-5 items-center text-xs ${tone} ${status === 'checking' ? 'git-motion-pending' : 'git-motion-enter'}`}
    >
      {t(`git.mergePreview.${status}`)}
    </p>
  )
}
