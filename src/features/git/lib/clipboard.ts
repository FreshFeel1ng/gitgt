import { writeClipboard } from '../../../lib/clipboard'
import { useUi } from '../store/ui'
import { recordCapturedError } from '../../../lib/error-log-api'
export async function copyText(
  text: string | Promise<string>,
  label?: string,
  current = () => true,
) {
  try {
    await writeClipboard(text, current)
    if (label && current()) useUi.getState().toast(label, 'success')
  } catch (error) {
    if (!current()) return
    // A failed read belongs to the originating Git operation, not the clipboard.
    if (typeof text !== 'string') await text
    recordCapturedError(error, 'git-clipboard-operation')
    useUi.getState().toast(error instanceof Error ? error.message : String(error), 'error')
  }
}
