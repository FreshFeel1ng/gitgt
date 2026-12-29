import type { GitRepositoryRefs } from './ipc'

// Upstream and remote-tracking ref names both include the remote prefix.
export function branchOnRemote(name: string, remote: string) {
  return remote && name.startsWith(remote + '/') ? name.slice(remote.length + 1) : ''
}

export function branchesOnRemote(snapshot: GitRepositoryRefs | null, remote: string) {
  const tips = new Map<string, string>()
  for (const ref of snapshot?.refs ?? []) {
    if (ref.kind !== 'remote') continue
    const name = branchOnRemote(ref.name, remote)
    if (name) tips.set(name, ref.sha)
  }
  return tips
}
