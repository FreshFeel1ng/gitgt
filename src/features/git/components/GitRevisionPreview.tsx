import { lazy, Suspense, useEffect, useState } from 'react'
import { useT } from '../i18n'
import { reportGitError } from '../lib/gitErrors'
import { isImagePath } from '../lib/gitImages'
import { api, errorCode } from '../lib/ipc'
import { GitPatchPreview } from './GitPatchPreview'
import { settingsButton } from './SettingsControls'

const GitImagePreview = lazy(() => import('./GitImagePreview'))
type Revision = { root: string; sha: string; parent: string | null; rel: string }

/** File history and stashes request just one preview for the selected revision. */
export function GitRevisionPreview(props: Revision) {
  if (isImagePath(props.rel))
    return (
      <Suspense fallback={null}>
        <GitImagePreview {...props} />
      </Suspense>
    )
  const { root, sha, parent, rel } = props
  return <TextPreview key={[root, sha, parent, rel].join('\0')} {...props} />
}

function TextPreview({ root, sha, parent, rel }: Revision) {
  const t = useT()
  const [attempt, setAttempt] = useState(0)
  const [diff, setDiff] = useState<
    Awaited<ReturnType<typeof api.gitGraphDiff>> | 'cancelled' | 'failed'
  >()
  useEffect(() => {
    let alive = true
    const id = `file-diff:${crypto.randomUUID()}`
    void api
      .gitGraphDiff(root, id, sha, parent, rel)
      .then((result) => {
        if (alive) setDiff(result)
      })
      .catch((error) => {
        if (!alive) return
        if (errorCode(error) === 'git.readCancelled') setDiff('cancelled')
        else {
          setDiff('failed')
          reportGitError(error, root)
        }
      })
    return () => {
      alive = false
      void api.gitCancelRead(id).catch(() => {})
    }
  }, [root, sha, parent, rel, attempt])
  if (typeof diff === 'string')
    return (
      <div className="m-auto flex items-center gap-2 text-xs" role="status">
        <span className={diff === 'failed' ? 'text-danger' : 'text-muted'}>
          {t(diff === 'failed' ? 'error.git.readFailed' : 'error.git.readCancelled')}
        </span>
        <button
          type="button"
          className={settingsButton}
          onClick={() => {
            setDiff(undefined)
            setAttempt((value) => value + 1)
          }}
        >
          {t('common.retry')}
        </button>
      </div>
    )
  if (!diff || diff.binary)
    return (
      <span className="m-auto text-xs text-muted" role="status">
        {t(diff ? 'diff.binary' : 'diff.loading')}
      </span>
    )
  return <GitPatchPreview patch={diff.patch} skipped={diff.truncated} />
}
