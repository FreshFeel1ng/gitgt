import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { t } from '../i18n'
import { api } from '../lib/ipc'
import {
  comparisonApi,
  comparisonPageSize,
  type GitComparison,
  type GitComparisonPage,
} from '../lib/gitComparison'
import GitComparisonDialog from './GitComparisonDialog'

const root = '/comparison'
const first = 'a'.repeat(40),
  second = 'b'.repeat(40)
const pair: GitComparison = {
  from: { kind: 'remote', name: 'origin/main' },
  to: { kind: 'local', name: 'topic' },
}
const resolved: GitComparison = {
  from: { kind: 'commit', name: first },
  to: { kind: 'commit', name: second },
}
const page: GitComparisonPage = {
  resolved,
  snapshot: 'frozen',
  files: [
    { path: 'code.ts', status: 'M' },
    { path: 'logo.png', status: 'A' },
  ],
  total: 2,
  added: 9,
  deleted: 4,
  fromOnly: 1,
  toOnly: 2,
  hasMore: false,
}
let host: HTMLElement, renderer: Root
const close = vi.fn()
const button = (label: string) =>
  [...document.querySelectorAll('button')].find(
    (node) =>
      node.getAttribute('aria-label') === label ||
      node.title === label ||
      node.textContent === label,
  )!
const click = (node: HTMLElement) => act(async () => node.click())
const mount = (initial = pair) =>
  act(async () =>
    renderer.render(<GitComparisonDialog root={root} initial={initial} onClose={close} />),
  )
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      disconnect() {}
    },
  )
  host = document.createElement('div')
  document.body.append(host)
  renderer = createRoot(host)
  vi.spyOn(api, 'gitCancelRead').mockResolvedValue(undefined)
  vi.spyOn(comparisonApi, 'files').mockResolvedValue(page)
  vi.spyOn(comparisonApi, 'diff').mockResolvedValue({
    patch: '@@ -1 +1 @@\n-old\n+new',
    binary: false,
    truncated: false,
  })
  vi.spyOn(comparisonApi, 'image').mockResolvedValue({
    mime: 'image/png',
    before: { data: null, skipped: false },
    after: { data: null, skipped: false },
  })
})
afterEach(async () => {
  await act(async () => renderer.unmount())
  host.remove()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  close.mockClear()
})
it('uses pinned endpoints, cancels abandoned patches, and skips text reads for images', async () => {
  let late!: (data: { patch: string; binary: boolean; truncated: boolean }) => void
  const diff = vi.mocked(comparisonApi.diff).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        late = resolve
      }),
  )
  await mount()
  expect(diff).toHaveBeenCalledWith(root, expect.any(String), resolved, 'code.ts')
  expect(host.querySelector('.git-motion-pending')?.textContent).toBe(t('diff.loading'))
  await click(button('logo.png'))
  expect(api.gitCancelRead).toHaveBeenCalledWith(diff.mock.calls[0][1])
  expect(comparisonApi.image).toHaveBeenCalledWith(
    root,
    expect.any(String),
    resolved,
    'logo.png',
    expect.any(Number),
  )
  await act(async () => late({ patch: 'obsolete', binary: false, truncated: false }))
  expect(host.textContent).not.toContain('obsolete')
  expect(diff).toHaveBeenCalledOnce()
  await click(button(t('git.compare.swap')))
  expect(comparisonApi.files).toHaveBeenLastCalledWith(
    root,
    expect.any(String),
    { from: pair.to, to: pair.from },
    0,
    '',
  )
  expect(api.gitCancelRead).toHaveBeenCalledWith(vi.mocked(comparisonApi.image).mock.calls[0][1])
})
it('pages files within one snapshot and retries a stale list from the beginning', async () => {
  const read = vi
    .mocked(comparisonApi.files)
    .mockResolvedValueOnce({ ...page, total: 101, hasMore: true })
    .mockRejectedValueOnce('stale listing')
  await mount()
  await click(button(t('git.tracking.next')))
  expect(read).toHaveBeenLastCalledWith(
    root,
    expect.any(String),
    pair,
    comparisonPageSize,
    page.snapshot,
  )
  expect(host.textContent).toContain('stale listing')
  expect(host.querySelector('.git-motion-pending')).toBeNull()
  expect(host.querySelector('[title="code.ts"]')).toBeNull()
  await click(button(t('git.refreshTip')))
  expect(read).toHaveBeenLastCalledWith(root, expect.any(String), pair, 0, '')
  expect(host.querySelector('[title="code.ts"]')).not.toBeNull()
})
it('separates untracked files and offers no staging or checkout actions', async () => {
  const initial: GitComparison = { from: pair.from, to: { kind: 'worktree' } }
  vi.mocked(comparisonApi.files).mockResolvedValue({
    ...page,
    resolved: initial,
    files: [...page.files, { path: 'local.txt', status: '??' }],
    total: 3,
    fromOnly: null,
    toOnly: null,
  })
  await mount(initial)
  expect(host.textContent).toContain(t('git.section.untracked'))
  await click(button('local.txt'))
  expect(comparisonApi.diff).toHaveBeenLastCalledWith(
    root,
    expect.any(String),
    initial,
    'local.txt',
  )
  await act(async () =>
    button('local.txt').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true })),
  )
  expect(document.querySelector('[data-context-menu]')).toBeNull()
  await click(host.querySelector<HTMLButtonElement>('.git-picker')!)
  expect(document.querySelector('[data-context-menu]')?.textContent).not.toContain(
    t('diff.worktree'),
  )
})
it('reads unique commits on demand for each direction without changing either comparison side', async () => {
  const read = vi.spyOn(comparisonApi, 'commits').mockResolvedValue({
    commits: [{ sha: second, subject: 'unique', author: 'Author', time: 3 }],
    hasMore: false,
  })
  await mount()
  expect(read).not.toHaveBeenCalled()
  for (const side of ['from', 'to'] as const) {
    const label = t(
      'git.tracking.exclusive',
      side === 'from'
        ? { source: 'origin/main', target: 'topic' }
        : { source: 'topic', target: 'origin/main' },
    )
    await click(button(label))
    expect(read).toHaveBeenLastCalledWith(root, expect.any(String), page.resolved, side, 0)
    expect(document.querySelector('[data-context-menu]')?.textContent).toContain('unique')
    await act(async () =>
      document.activeElement!.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
      ),
    )
    expect(close).not.toHaveBeenCalled()
  }
  expect(comparisonApi.files).toHaveBeenCalledOnce()
})
it('chooses a tag by full name without opening the tag editor', async () => {
  const read = vi.spyOn(api, 'gitTagPage').mockResolvedValue({
    tags: [{ kind: 'local', name: 'v1.0', sha: first, commit: second }],
    hasMore: false,
  })
  await mount()
  expect(read).not.toHaveBeenCalled()
  await click(host.querySelector<HTMLButtonElement>('.git-picker')!)
  await click(button(t('git.graph.tagLabel')))
  await click(button('v1.0'))
  expect(comparisonApi.files).toHaveBeenLastCalledWith(
    root,
    expect.any(String),
    { from: { kind: 'tag', name: 'v1.0' }, to: pair.to },
    0,
    '',
  )
  expect(close).not.toHaveBeenCalled()
})
