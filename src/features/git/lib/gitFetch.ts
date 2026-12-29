import type { GitRepositoryRefs } from './ipc'
export function defaultFetchRemote(refs: GitRepositoryRefs) {
  if (refs.defaultFetchRemote !== undefined) return refs.defaultFetchRemote
  const upstream = refs.refs.find(
    (ref) => ref.kind === 'local' && ref.name === refs.current,
  )?.upstream
  return (
    refs.remotes.find((item) => upstream?.startsWith(`${item.name}/`))?.name ??
    refs.remotes.find((item) => item.name === 'origin')?.name ??
    refs.remotes[0]?.name ??
    ''
  )
}
