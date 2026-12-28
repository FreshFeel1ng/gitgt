import { useEffect, useState } from 'react'
import { reportGitError } from './gitErrors'
import { isImagePath } from './gitImages'
import { api, errorCode } from './ipc'

/** File history and stashes render either an image comparison or a revision patch. */
export function useGitRevisionPreview(
  root: string,
  sha: string | undefined,
  parent: string | null,
  path: string | undefined,
) {
  const image = isImagePath(path ?? '')
  const key = [root, sha, parent, path].join('\0')
  const [result, setResult] = useState<{
    key: string
    diff: Awaited<ReturnType<typeof api.gitGraphDiff>>
  } | null>(null)
  useEffect(() => {
    setResult(null)
    if (!sha || !path || image) return
    let alive = true
    const id = `file-diff:${crypto.randomUUID()}`
    void api
      .gitGraphDiff(root, id, sha, parent, path)
      .then((diff) => {
        if (alive) setResult({ key, diff })
      })
      .catch((error) => {
        if (alive && errorCode(error) !== 'git.readCancelled') reportGitError(error, root)
      })
    return () => {
      alive = false
      void api.gitCancelRead(id).catch(() => {})
    }
  }, [root, sha, parent, path])
  return { image, diff: result?.key === key ? result.diff : null }
}
