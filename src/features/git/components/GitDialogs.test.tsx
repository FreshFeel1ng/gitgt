import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it, vi } from 'vitest'
import {
  api,
  type GitBranchTarget,
  type GitIdentityInfo,
  type GitMergeDialogOptions,
  type GitMergePreviewResult,
  type GitPreferences,
  type GitStatus,
} from '../lib/ipc'
import { applyLocale, t } from '../i18n'
import { useGit } from '../store/git'
import { useWorkspace } from '../store/workspace'
import { GitDialogs } from './GitDialogs'
import { GitHistoryDialogs } from './GitHistoryDialogs'

const branch = {
  name: 'release/next',
  kind: 'local' as const,
  current: false,
  upstream: '',
  sha: 'a'.repeat(40),
  time: 1,
  subject: 'release',
}

async function mountMerge(
  integrate: (
    root: string,
    target: GitBranchTarget,
    rebase: boolean,
    options?: GitMergeDialogOptions,
  ) => Promise<boolean>,
  projectPreferences?: Partial<GitPreferences>,
  kind: 'merge' | 'rebase' = 'merge',
) {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  applyLocale('en')
  const initialGit = useGit.getState()
  const initialWorkspace = useWorkspace.getState()
  const root = '/merge-dialog-test'
  useGit.setState({
    busy: null,
    integrateBranch: integrate,
    projectPreferences: projectPreferences
      ? {
          [root]: { ...initialGit.preferences, ...projectPreferences },
        }
      : {},
  })
  useWorkspace.setState({
    roots: [{ id: root, name: 'merge-dialog-test', isGitRepo: true }],
    activeRootId: root,
  })
  const close = vi.fn()
  const host = document.createElement('div')
  document.body.append(host)
  const renderer = createRoot(host)
  await act(async () =>
    renderer.render(
      <GitDialogs dialog={{ kind, root, current: 'main', branch }} onClose={close} />,
    ),
  )
  return {
    close,
    host,
    root,
    restore: async () => {
      await act(async () => renderer.unmount())
      host.remove()
      useGit.setState(initialGit, true)
      useWorkspace.setState(initialWorkspace, true)
      vi.restoreAllMocks()
      vi.unstubAllGlobals()
    },
  }
}

it('shows rebase as current branch plus base, replaying onto the rewritten current branch', async () => {
  const integrate = vi.fn(async () => true)
  const { host, restore } = await mountMerge(integrate, undefined, 'rebase')
  try {
    const direction = host
      .querySelector<HTMLElement>('[data-rebase-direction-arrow]')!
      .closest<HTMLElement>('[role="group"]')!
    const source = direction.querySelector('[data-branch-direction-source]')!
    const base = direction.querySelector('[data-rebase-base]')!
    const rewritten = direction.querySelector('[data-branch-direction-target]')!
    const inputs = direction.querySelector<HTMLElement>('[data-rebase-inputs]')!
    const sourceName = source.querySelector<HTMLElement>('.truncate.font-semibold')!
    const baseName = base.querySelector<HTMLElement>('.truncate.font-semibold')!

    expect(inputs.className).toContain('grid-cols-[minmax(0,1fr)_auto]')
    expect(base.compareDocumentPosition(source) & Node.DOCUMENT_POSITION_PRECEDING).toBeTruthy()
    expect(sourceName.title).toBe('main')
    expect(source.getAttribute('data-tip')).toBe('main')
    expect(sourceName.classList.contains('truncate')).toBe(true)
    expect(baseName.title).toBe(branch.name)
    expect(base.getAttribute('data-tip')).toBe(branch.name)
    expect(baseName.classList.contains('truncate')).toBe(true)
    expect(source.textContent).toContain(t('git.rebase.direction.current'))
    expect(source.textContent).toContain('main')
    expect(base.textContent).toContain(t('git.rebase.direction.base'))
    expect(base.textContent).toContain(branch.name)
    expect(rewritten.textContent).toContain(t('git.rebase.direction.rewritten'))
    expect(rewritten.textContent).toContain('main')
    expect(direction.querySelector('[data-rebase-dashed-line]')).not.toBeNull()
    expect(host.textContent).toContain(
      t('git.rebaseConfirm', { current: 'main', branch: branch.name }),
    )
  } finally {
    await restore()
  }
})

it('keeps Merge direction as a solid source-to-current arrow', async () => {
  const integrate = vi.fn(async () => true)
  const { host, restore } = await mountMerge(integrate)
  try {
    const direction = host.querySelector<HTMLElement>('[role="group"]')!
    const source = direction.querySelector('[data-branch-direction-source]')!
    const target = direction.querySelector('[data-branch-direction-target]')!

    expect(source.textContent).toBe(branch.name)
    expect(target.textContent).toBe('main')
    expect(direction.children[1].textContent?.trim()).toBe('→')
    expect(direction.querySelector('[data-rebase-direction-arrow]')).toBeNull()
    expect(host.textContent).toContain(
      t('git.mergeConfirm', { current: 'main', branch: branch.name }),
    )
  } finally {
    await restore()
  }
})

it('keeps merge available in every preview state and only expands the conflict paths on request', async () => {
  const read = vi
    .spyOn(api, 'gitMergePreview')
    .mockResolvedValue({ kind: 'conflicts', count: 24, paths: ['nested/file.txt', 'README.md'] })
  const integrate = vi.fn(async () => true)
  const { root, host, restore } = await mountMerge(integrate)
  try {
    expect(read).toHaveBeenCalledWith(
      root,
      expect.stringMatching(/^merge-preview:/),
      'local',
      branch.name,
    )
    const disclosure = host.querySelector<HTMLButtonElement>('[role="status"] button')!
    expect(disclosure.textContent).toContain(t('git.mergePreview.conflicts', { count: 24 }))
    expect(host.textContent).not.toContain('nested/file.txt')
    disclosure.focus()
    for (const expanded of [true, false, true]) {
      await act(async () => disclosure.click())
      expect(document.activeElement).toBe(disclosure)
      expect(disclosure.getAttribute('aria-expanded')).toBe(String(expanded))
      expect(host.textContent?.includes('nested/file.txt')).toBe(expanded)
      expect(host.textContent?.includes('+22')).toBe(expanded)
    }
    expect(read).toHaveBeenCalledOnce()
    expect(integrate).not.toHaveBeenCalled()
    expect(host.querySelector<HTMLButtonElement>('button[type=submit]')!.disabled).toBe(false)
  } finally {
    await restore()
  }
})

it('starts a merge immediately while its forecast is pending and cancels the abandoned read', async () => {
  const preview = vi.spyOn(api, 'gitMergePreview').mockImplementation(() => new Promise(() => {}))
  const cancel = vi.spyOn(api, 'gitCancelRead').mockResolvedValue(undefined)
  let finish!: (ok: boolean) => void
  const integrate = vi.fn(
    () =>
      new Promise<boolean>((resolve) => {
        finish = resolve
      }),
  )
  const { host, close, restore } = await mountMerge(integrate)
  try {
    expect(host.textContent).toContain(t('git.mergePreview.checking'))
    await act(async () => host.querySelector<HTMLButtonElement>('button[type=submit]')!.click())
    expect(integrate).toHaveBeenCalledOnce()
    expect(cancel).toHaveBeenCalledWith(preview.mock.calls[0][1])
    await act(async () => finish(true))
    expect(close).toHaveBeenCalledOnce()
  } finally {
    await restore()
  }
})

it('uses the selected commit for history merge, forgets late predictions and never starts a preview for rebase', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  const host = document.createElement('div')
  document.body.append(host)
  const renderer = createRoot(host)
  const cancel = vi.spyOn(api, 'gitCancelRead').mockResolvedValue(undefined)
  let stale!: (p: GitMergePreviewResult) => void
  const read = vi
    .spyOn(api, 'gitMergePreview')
    .mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          stale = resolve
        }),
    )
    .mockRejectedValueOnce(new Error('old Git'))
    .mockImplementation(() => new Promise(() => {}))
  const root = '/repo'
  const render = async (sha: string, action: 'merge' | 'rebase' = 'merge') =>
    act(async () =>
      renderer.render(
        <GitHistoryDialogs
          dialog={{
            root,
            action,
            head: 'b'.repeat(40),
            branch: 'main',
            commit: {
              sha,
              parents: [],
              time: 0,
              subject: 'merge',
              author: 'User',
              email: 'user@example.invalid',
            },
          }}
          onClose={() => {}}
          onChanged={() => {}}
        />,
      ),
    )
  try {
    await render(branch.sha)
    expect(read).toHaveBeenCalledWith(root, expect.any(String), 'commit', branch.sha)
    await render('c'.repeat(40))
    expect(cancel).toHaveBeenCalledWith(read.mock.calls[0][1])
    await act(async () => stale({ kind: 'clean' }))
    expect(host.textContent).toContain(t('git.mergePreview.unavailable'))
    expect(host.textContent).not.toContain(t('git.mergePreview.clean'))
    await render(branch.sha, 'rebase')
    expect(read).toHaveBeenCalledTimes(2)
    await render(branch.sha)
    await act(async () => renderer.render(null))
    expect(cancel).toHaveBeenCalledWith(read.mock.calls[2][1])
  } finally {
    await act(async () => renderer.unmount())
    host.remove()
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  }
})

it('shows the temporary identity scope note only while the temporary author mode is selected', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  applyLocale('en')
  const initialGit = useGit.getState()
  const initialWorkspace = useWorkspace.getState()
  const root = '/identity-dialog-test'
  const info: GitIdentityInfo = {
    global: { name: 'Global', email: 'global@example.test' },
    effective: { name: 'Project', email: 'project@example.test' },
    useGlobal: false,
  }
  vi.spyOn(api, 'gitIdentity').mockResolvedValue(info)
  useGit.setState({ busy: null, identities: { [root]: info }, temporaryIdentities: {} })
  useWorkspace.setState({
    roots: [{ id: root, name: 'Identity', isGitRepo: true }],
    activeRootId: root,
  })
  const host = document.createElement('div')
  document.body.append(host)
  const renderer = createRoot(host)
  try {
    await act(async () =>
      renderer.render(<GitDialogs dialog={{ kind: 'identity', root }} onClose={vi.fn()} />),
    )
    expect(host.textContent).not.toContain(t('git.temporaryIdentityHint'))
    const temporaryMode = [...host.querySelectorAll<HTMLButtonElement>('button')].find(
      (button) => button.textContent?.trim() === t('git.temporaryIdentity'),
    )!
    await act(async () => temporaryMode.click())
    expect(host.textContent).toContain(t('git.temporaryIdentityHint'))
  } finally {
    await act(async () => renderer.unmount())
    host.remove()
    useGit.setState(initialGit, true)
    useWorkspace.setState(initialWorkspace, true)
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  }
})

it('preserves the exact user-entered casing when renaming a branch', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  applyLocale('en')
  const initialGit = useGit.getState()
  const initialWorkspace = useWorkspace.getState()
  const root = '/rename-branch-case'
  const renameBranch = vi.fn(async () => true)
  vi.spyOn(api, 'gitWorktreeList').mockResolvedValue([])
  useGit.setState({ busy: null, renameBranch })
  useWorkspace.setState({
    roots: [{ id: root, name: 'Rename', isGitRepo: true }],
    activeRootId: root,
  })
  const host = document.createElement('div')
  document.body.append(host)
  const renderer = createRoot(host)
  try {
    await act(async () =>
      renderer.render(
        <GitDialogs dialog={{ kind: 'rename', root, current: 'main', branch }} onClose={vi.fn()} />,
      ),
    )
    const input = host.querySelector<HTMLInputElement>(
      `input[aria-label="${t('git.renameNewName')}"]`,
    )
    await vi.waitFor(() => expect(api.gitWorktreeList).toHaveBeenCalledOnce())
    expect(input?.getAttribute('autocapitalize')).toBe('none')
    expect(input?.getAttribute('autocorrect')).toBe('off')
    const valueSetter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!
    await act(async () => {
      valueSetter.call(input, 'feature/MiXeD-Case')
      input!.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await act(async () =>
      host
        .querySelector<HTMLFormElement>('form')!
        .dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })),
    )
    await vi.waitFor(() =>
      expect(renameBranch).toHaveBeenCalledWith(
        root,
        { name: branch.name, kind: branch.kind },
        'feature/MiXeD-Case',
      ),
    )
  } finally {
    await act(async () => renderer.unmount())
    host.remove()
    useGit.setState(initialGit, true)
    useWorkspace.setState(initialWorkspace, true)
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  }
})

it('defaults both merge options on and passes the current choices to Git', async () => {
  const integrate = vi.fn(
    async (
      _root: string,
      _target: GitBranchTarget,
      _rebase: boolean,
      _options?: GitMergeDialogOptions,
    ) => true,
  )
  const { close, host, root, restore } = await mountMerge(integrate)
  try {
    const commit = host.querySelector<HTMLInputElement>(
      `input[aria-label="${t('git.settings.mergeAutoCommit')}"]`,
    )!
    const log = host.querySelector<HTMLInputElement>(
      `input[aria-label="${t('git.settings.mergeLog')}"]`,
    )!
    expect(commit.checked).toBe(true)
    expect(log.checked).toBe(true)
    await act(async () => log.click())
    await act(async () => host.querySelector<HTMLButtonElement>('button[type="submit"]')!.click())
    expect(integrate).toHaveBeenCalledWith(
      root,
      expect.objectContaining({ name: branch.name, kind: branch.kind }),
      false,
      { commit: true, log: false },
    )
    expect(close).toHaveBeenCalledOnce()
  } finally {
    await restore()
  }
})

it('uses project merge defaults over global configuration', async () => {
  const integrate = vi.fn(
    async (
      _root: string,
      _target: GitBranchTarget,
      _rebase: boolean,
      _options?: GitMergeDialogOptions,
    ) => true,
  )
  const { host, restore } = await mountMerge(integrate, {
    mergeAutoCommit: false,
    mergeLog: false,
  })
  try {
    expect(
      host.querySelector<HTMLInputElement>(
        `input[aria-label="${t('git.settings.mergeAutoCommit')}"]`,
      )!.checked,
    ).toBe(false)
    expect(
      host.querySelector<HTMLInputElement>(`input[aria-label="${t('git.settings.mergeLog')}"]`)!
        .checked,
    ).toBe(false)
  } finally {
    await restore()
  }
})

it('closes the merge dialog when Git leaves an operation for recovery', async () => {
  const integrate = vi.fn(
    async (
      root: string,
      _target: GitBranchTarget,
      _rebase: boolean,
      _options?: GitMergeDialogOptions,
    ) => {
      const status: GitStatus = {
        isRepo: true,
        branch: 'main',
        head: 'b'.repeat(40),
        ahead: 0,
        behind: 0,
        staged: [],
        changes: [],
        untracked: [],
        conflicts: [],
        operation: { kind: 'merge', label: 'Merge', canSkip: false },
        pendingMessage: 'Merge branch release/next',
        error: null,
      }
      useGit.setState((state) => ({ statuses: { ...state.statuses, [root]: status } }))
      return false
    },
  )
  const { close, host, restore } = await mountMerge(integrate)
  try {
    await act(async () => host.querySelector<HTMLButtonElement>('button[type="submit"]')!.click())
    expect(close).toHaveBeenCalledOnce()
  } finally {
    await restore()
  }
})
