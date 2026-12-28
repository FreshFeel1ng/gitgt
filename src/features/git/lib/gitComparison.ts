import { nativeCall as invoke } from '../../../lib/api'
import type { api, GitGraphFiles, GitTrackingPage } from './ipc'

export type GitCompareTarget =
  { kind: 'commit' | 'local' | 'remote' | 'tag'; name: string } | { kind: 'worktree' }
export type GitComparison = { from: GitCompareTarget; to: GitCompareTarget }
export type GitComparisonPage = GitGraphFiles & {
  total: number
  added: number
  deleted: number
  fromOnly: number | null
  toOnly: number | null
  snapshot: string
  resolved: GitComparison
}

export const comparisonPageSize = 100
export const comparisonApi = {
  files: (root: string, requestId: string, comparison: GitComparison, offset = 0, snapshot = '') =>
    invoke<GitComparisonPage>('git_comparison_files', {
      root,
      requestId,
      comparison,
      offset,
      limit: comparisonPageSize,
      snapshot,
    }),
  commits: (
    root: string,
    requestId: string,
    comparison: GitComparison,
    side: 'from' | 'to',
    offset = 0,
  ) =>
    invoke<Pick<GitTrackingPage, 'commits' | 'hasMore'>>('git_comparison_commits', {
      root,
      requestId,
      comparison,
      side,
      offset,
    }),
  diff: (root: string, requestId: string, comparison: GitComparison, rel: string) =>
    invoke<Awaited<ReturnType<typeof api.gitGraphDiff>>>('git_comparison_diff', {
      root,
      requestId,
      comparison,
      rel,
    }),
  image: (root: string, requestId: string, comparison: GitComparison, rel: string, limit: number) =>
    invoke<Awaited<ReturnType<typeof api.gitImageComparison>>>('git_comparison_image', {
      root,
      requestId,
      comparison,
      rel,
      limit,
    }),
}
