import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { writeClipboard } from './clipboard'
const clipboardDescriptor = Object.getOwnPropertyDescriptor(navigator, 'clipboard')
const commandDescriptor = Object.getOwnPropertyDescriptor(document, 'execCommand')
beforeEach(() => {
  document.body.replaceChildren()
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: undefined })
})
afterEach(() => {
  document.body.replaceChildren()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  if (clipboardDescriptor) Object.defineProperty(navigator, 'clipboard', clipboardDescriptor)
  else Reflect.deleteProperty(navigator, 'clipboard')
  if (commandDescriptor) Object.defineProperty(document, 'execCommand', commandDescriptor)
  else Reflect.deleteProperty(document, 'execCommand')
})
function deferredClipboard() {
  class Item {
    constructor(readonly data: Record<string, Promise<Blob>>) {}
  }
  vi.stubGlobal('ClipboardItem', Item)
  const write = vi.fn(async ([item]: Item[]) => {
    await item.data['text/plain']
  })
  const writeText = vi.fn().mockResolvedValue(undefined)
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { write, writeText } })
  return { write, writeText }
}
describe('clipboard compatibility', () => {
  it('starts the write in the gesture and supplies the complete text after the read', async () => {
    const { write, writeText } = deferredClipboard()
    let resolve!: (value: string) => void
    const pending = writeClipboard(new Promise<string>((done) => (resolve = done)))
    expect(write).toHaveBeenCalledOnce()
    const data = write.mock.calls[0][0][0].data['text/plain']
    const message = '修复\n\n  first line\nsecond line 🧪'
    resolve(message)
    await pending
    const blob = await data
    expect(blob.type).toBe('text/plain')
    const reader = new FileReader()
    const loaded = new Promise((done) => (reader.onloadend = done))
    reader.readAsText(blob)
    await loaded
    expect(reader.result).toBe(message)
    expect(writeText).not.toHaveBeenCalled()
  })
  it('preserves read errors even when the WebView rejects before consuming the item', async () => {
    const { write, writeText } = deferredClipboard()
    write.mockRejectedValue(new Error('denied'))
    const error = { code: 'git.readCancelled' }
    await expect(writeClipboard(Promise.reject(error))).rejects.toBe(error)
    await writeClipboard(Promise.resolve('body'))
    expect(writeText.mock.calls).toEqual([['body']])
  })
  it('never supplies stale data or retries after another action supersedes the request', async () => {
    const { write, writeText } = deferredClipboard()
    let active = true
    const pending = writeClipboard(Promise.resolve('old'), () => active)
    active = false
    await expect(pending).rejects.toMatchObject({ name: 'AbortError' })
    expect(write).toHaveBeenCalledOnce()
    expect(writeText).not.toHaveBeenCalled()
    vi.stubGlobal('ClipboardItem', undefined)
    await writeClipboard(Promise.resolve('old'), () => active)
    await writeClipboard(Promise.resolve('new'))
    expect(writeText.mock.calls).toEqual([['new']])
  })
  it('uses the modern API without creating a fallback element', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
    await writeClipboard('repository name')
    expect(writeText).toHaveBeenCalledWith('repository name')
    expect(document.querySelector('[data-clipboard-fallback]')).toBeNull()
  })
  it('copies when the Clipboard API is missing and restores focused input selection', async () => {
    const input = document.createElement('input')
    input.value = 'commit message'
    document.body.append(input)
    input.focus()
    input.setSelectionRange(2, 8, 'backward')
    const command = vi.fn(() => {
      expect(document.querySelector<HTMLTextAreaElement>('[data-clipboard-fallback]')?.value).toBe(
        'copy me',
      )
      return true
    })
    Object.defineProperty(document, 'execCommand', { configurable: true, value: command })
    await writeClipboard('copy me')
    expect(command).toHaveBeenCalledWith('copy')
    expect(document.activeElement).toBe(input)
    expect([input.selectionStart, input.selectionEnd, input.selectionDirection]).toEqual([
      2,
      8,
      'backward',
    ])
    expect(document.querySelector('[data-clipboard-fallback]')).toBeNull()
  })
  it('falls back after permission rejection and restores a contenteditable text range', async () => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: vi.fn().mockRejectedValue(new Error('denied')) },
    })
    Object.defineProperty(document, 'execCommand', { configurable: true, value: vi.fn(() => true) })
    const editor = document.createElement('div')
    editor.contentEditable = 'true'
    editor.tabIndex = 0
    editor.textContent = 'commit body'
    document.body.append(editor)
    editor.focus()
    const range = document.createRange()
    range.setStart(editor.firstChild!, 1)
    range.setEnd(editor.firstChild!, 6)
    document.getSelection()?.removeAllRanges()
    document.getSelection()?.addRange(range)
    await writeClipboard('SHA')
    expect(document.activeElement).toBe(editor)
    const restored = document.getSelection()?.getRangeAt(0)
    expect([restored?.startContainer, restored?.startOffset, restored?.endOffset]).toEqual([
      editor.firstChild,
      1,
      6,
    ])
  })
  it('reports failure and removes the fallback field without losing focus', async () => {
    const input = document.createElement('textarea')
    input.value = 'draft'
    document.body.append(input)
    input.focus()
    input.setSelectionRange(1, 4)
    Object.defineProperty(document, 'execCommand', {
      configurable: true,
      value: vi.fn(() => false),
    })
    await expect(writeClipboard('copy me')).rejects.toThrow('Could not copy')
    expect(document.activeElement).toBe(input)
    expect(input.selectionStart).toBe(1)
    expect(input.selectionEnd).toBe(4)
    expect(document.querySelector('[data-clipboard-fallback]')).toBeNull()
  })
})
