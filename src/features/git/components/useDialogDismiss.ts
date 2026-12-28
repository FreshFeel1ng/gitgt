import { useEffect, type MouseEvent, type RefObject } from 'react'
import { isCompositionKey } from '../../../shared/keyboard'
import { useUi } from '../store/ui'
import { dismissOnBackdrop } from './dialogBackdrop'

function overlayOpen() {
  const { confirmReq, promptReq } = useUi.getState()
  return confirmReq || promptReq || document.querySelector('[data-context-menu]')
}

export function cycleDialogTab(
  event: Pick<KeyboardEvent, 'shiftKey' | 'preventDefault'>,
  scope: HTMLElement | null,
) {
  if (!scope) return
  const controls = [
    ...scope.querySelectorAll<HTMLElement>(
      'button:not(:disabled), input:not(:disabled), textarea:not(:disabled), [tabindex="0"]:not(:disabled)',
    ),
  ].filter((node) => node.getClientRects().length)
  const first = controls[0],
    last = controls.at(-1)
  if (document.activeElement !== (event.shiftKey ? first : last)) return
  event.preventDefault()
  const next = event.shiftKey ? last : first
  next?.focus()
}

/** A background dialog must leave Escape and backdrop clicks to the active layer. */
export function useDialogDismiss(
  onClose: () => void,
  blocked = false,
  tabScope?: RefObject<HTMLElement | null>,
) {
  useEffect(() => {
    if (blocked && !tabScope) return
    const key = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' && event.key !== 'Tab') return
      if (isCompositionKey(event) || overlayOpen()) return
      if (event.key === 'Tab') return cycleDialogTab(event, tabScope?.current ?? null)
      if (blocked) return
      event.preventDefault()
      event.stopImmediatePropagation()
      onClose()
    }
    window.addEventListener('keydown', key, true)
    return () => window.removeEventListener('keydown', key, true)
  }, [blocked, onClose, tabScope])
  return (event: MouseEvent) => dismissOnBackdrop(event, onClose, !blocked && !overlayOpen())
}
