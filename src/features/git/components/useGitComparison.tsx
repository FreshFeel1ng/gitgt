import { lazy, Suspense, useState } from 'react'
import { createPortal } from 'react-dom'
import type { GitComparison, GitCompareTarget } from '../lib/gitComparison'
import { useT } from '../i18n'
import type { MenuItem } from './ContextMenu'
import type { BranchMenuTarget } from './branchContextMenu'

const Dialog = lazy(() => import('./GitComparisonDialog'))

export function useGitComparison(root: string) {
  const t = useT()
  const [current, setCurrent] = useState<{ root: string; pair: GitComparison } | null>(null)
  const open = (from: GitCompareTarget, to: GitCompareTarget) =>
    setCurrent({ root, pair: { from, to } })
  const working = (from: GitCompareTarget): MenuItem => ({
    label: t('git.compare.working'),
    onClick: () => open(from, { kind: 'worktree' }),
  })
  const branchItems = (branch: BranchMenuTarget, base?: string, head?: string): MenuItem[] => {
    const from: GitCompareTarget = { kind: branch.kind, name: branch.name }
    const items = [working(from)]
    if (!(branch.current || (branch.kind === 'local' && branch.name === base)) && head) {
      const to: GitCompareTarget = base
        ? { kind: 'local', name: base }
        : { kind: 'commit', name: head }
      items.unshift({ label: t('git.compare.current'), onClick: () => open(from, to) })
    }
    return items
  }
  const dialog =
    current?.root === root
      ? createPortal(
          <Suspense fallback={null}>
            <Dialog
              key={root}
              root={root}
              initial={current.pair}
              onClose={() => setCurrent(null)}
            />
          </Suspense>,
          document.body,
        )
      : null
  return { open, working, branchItems, dialog }
}
