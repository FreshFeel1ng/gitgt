import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  showGitHubRepositories,
  type GitHubRepositoriesHost,
  type GitHubRepository,
  type GitHubRepositoryList,
} from './workspace-github'

const boundary = vi.hoisted(() => ({ call: vi.fn() }))
vi.mock('./lib/api', () => ({ nativeCall: boundary.call }))

const repositories: GitHubRepository[] = [
  {
    nameWithOwner: 'FreshFeel1ng/gitgt',
    name: 'gitgt',
    owner: 'FreshFeel1ng',
    url: 'https://github.com/FreshFeel1ng/gitgt',
    cloneUrl: 'https://github.com/FreshFeel1ng/gitgt.git',
    description: 'Build <tools> & helpers',
    visibility: 'PUBLIC',
    isPrivate: false,
    isFork: true,
    isArchived: false,
    language: 'TypeScript',
    defaultBranch: 'main',
    updatedAt: '2026-12-30T02:01:35Z',
    pushedAt: '2026-12-29T06:53:12Z',
  },
  {
    nameWithOwner: 'FreshFeel1ng/secret-tool',
    name: 'secret-tool',
    owner: 'FreshFeel1ng',
    url: 'https://github.com/FreshFeel1ng/secret-tool',
    cloneUrl: 'https://github.com/FreshFeel1ng/secret-tool.git',
    description: null,
    visibility: 'PRIVATE',
    isPrivate: true,
    isFork: false,
    isArchived: true,
    language: 'Rust',
    defaultBranch: 'master',
    updatedAt: null,
    pushedAt: '2026-12-28T00:00:00Z',
  },
  {
    nameWithOwner: 'FreshFeel1ng/notes',
    name: 'notes',
    owner: 'FreshFeel1ng',
    url: 'https://github.com/FreshFeel1ng/notes',
    cloneUrl: 'https://github.com/FreshFeel1ng/notes.git',
    description: 'Personal notes',
    visibility: 'INTERNAL',
    isPrivate: true,
    isFork: false,
    isArchived: false,
    language: null,
    defaultBranch: 'main',
    updatedAt: '2026-12-20T08:00:00Z',
    pushedAt: null,
  },
]

const listing: GitHubRepositoryList = {
  account: 'FreshFeel1ng',
  host: 'github.com',
  limit: 200,
  repositories,
}

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (error: unknown) => void
  const promise = new Promise<T>((ok, fail) => {
    resolve = ok
    reject = fail
  })
  return { promise, resolve, reject }
}

function mount(overrides: Partial<GitHubRepositoriesHost> = {}) {
  const dialog = document.createElement('dialog')
  dialog.innerHTML =
    '<form><h2>GitHub</h2><div class="repository-dialog-body"></div><p class="form-error danger"></p><div class="dialog-actions"><button type="button" data-cancel>Cancel</button><button type="submit">Submit</button></div></form>'
  document.body.append(dialog)
  const form = dialog.querySelector('form')!
  let submitCount = 0
  form.addEventListener('submit', () => {
    submitCount += 1
  })
  const close = vi.fn()
  const clone = vi.fn()
  const error = vi.fn()
  showGitHubRepositories({
    t: (key) => key,
    show: (_title, body) => {
      form.querySelector('.repository-dialog-body')!.innerHTML = body
      return form
    },
    close,
    closeLabel: 'Close',
    clone,
    error,
    alive: (candidate) => candidate.isConnected,
    ...overrides,
  })
  return {
    dialog,
    form,
    close,
    clone,
    error,
    results: form.querySelector<HTMLElement>('[data-github-results]')!,
    search: form.querySelector<HTMLInputElement>('[data-github-search]')!,
    refresh: form.querySelector<HTMLButtonElement>('[data-github-refresh]')!,
    submits: () => submitCount,
  }
}

async function loaded(overrides: Partial<GitHubRepositoriesHost> = {}) {
  boundary.call.mockResolvedValueOnce(listing)
  const view = mount(overrides)
  await vi.waitFor(() => expect(view.results.textContent).toContain('FreshFeel1ng/gitgt'))
  return view
}

afterEach(() => {
  document.body.replaceChildren()
  boundary.call.mockReset()
})

describe('GitHub repositories dialog', () => {
  it('shows the signed-in account, escaped repository details and safe controls', async () => {
    const view = await loaded()
    expect(boundary.call).toHaveBeenCalledWith('git_github_repositories')
    const summary = view.form.querySelector('[data-github-summary]')!
    expect(summary.textContent).toContain('GitHub 账号')
    expect(summary.textContent).toContain('@FreshFeel1ng')
    expect(summary.textContent).toContain('3/3')
    expect(view.results.textContent).toContain('FreshFeel1ng/gitgt')
    expect(view.results.textContent).toContain('Build <tools> & helpers')
    expect(view.results.querySelector('tools')).toBeNull()
    expect(view.results.textContent).toContain('公开')
    expect(view.results.textContent).toContain('Fork')
    expect(view.results.textContent).toContain('私有')
    expect(view.results.textContent).toContain('内部')
    expect(view.results.textContent).toContain('已归档')
    expect(view.results.textContent).toContain('TypeScript')
    expect(view.results.textContent).toContain('最近更新 2026-12-30')
    expect(view.results.textContent).toContain('最近更新 2026-12-28')

    const close = view.form.querySelector<HTMLButtonElement>('[data-github-close]')!
    expect(close.getAttribute('aria-label')).toBe('Close')
    expect(close.title).toBe('Close')
    close.click()
    expect(view.close).toHaveBeenCalledOnce()
    expect(view.form.querySelector<HTMLButtonElement>('button[type="submit"]')!.hidden).toBe(true)
    expect(view.form.querySelector<HTMLButtonElement>('[data-cancel]')!.textContent).toBe('Close')
  })

  it('filters by search text, description and language without submitting the dialog', async () => {
    const view = await loaded()
    view.search.value = 'helpers'
    view.search.dispatchEvent(new Event('input', { bubbles: true }))
    expect(view.results.querySelectorAll('.github-repo')).toHaveLength(1)
    expect(view.results.textContent).toContain('FreshFeel1ng/gitgt')
    expect(view.form.querySelector('[data-github-summary]')!.textContent).toContain('1/3')

    view.search.value = 'RUST'
    view.search.dispatchEvent(new Event('input', { bubbles: true }))
    expect(view.results.querySelectorAll('.github-repo')).toHaveLength(1)
    expect(view.results.textContent).toContain('FreshFeel1ng/secret-tool')

    view.search.value = 'missing'
    view.search.dispatchEvent(new Event('input', { bubbles: true }))
    expect(view.results.querySelectorAll('.github-repo')).toHaveLength(0)
    expect(view.results.textContent).toContain('没有匹配仓库')

    const submitEvent = new Event('submit', { bubbles: true, cancelable: true })
    view.form.dispatchEvent(submitEvent)
    expect(submitEvent.defaultPrevented).toBe(true)
    expect(view.submits()).toBe(0)
  })

  it('combines private and fork filters with search and resets them', async () => {
    const view = await loaded()
    const filter = (name: string) =>
      view.form.querySelector<HTMLButtonElement>(`[data-github-filter="${name}"]`)!

    filter('private').click()
    expect(view.results.querySelectorAll('.github-repo')).toHaveLength(2)
    expect(view.results.textContent).not.toContain('FreshFeel1ng/gitgt')
    expect(view.results.textContent).toContain('FreshFeel1ng/secret-tool')
    expect(view.results.textContent).toContain('FreshFeel1ng/notes')
    expect(filter('private').getAttribute('aria-pressed')).toBe('true')

    filter('fork').click()
    expect(view.results.querySelectorAll('.github-repo')).toHaveLength(1)
    expect(view.results.textContent).toContain('FreshFeel1ng/gitgt')

    filter('all').click()
    view.search.value = 'secret'
    view.search.dispatchEvent(new Event('input', { bubbles: true }))
    expect(view.results.querySelectorAll('.github-repo')).toHaveLength(1)
    expect(view.results.textContent).toContain('FreshFeel1ng/secret-tool')
  })

  it('passes the selected repository to the clone callback', async () => {
    const view = await loaded()
    view.results.querySelector<HTMLButtonElement>('[data-github-clone="1"]')!.click()
    expect(view.clone).toHaveBeenCalledOnce()
    expect(view.clone).toHaveBeenCalledWith(repositories[1])
    expect(boundary.call).not.toHaveBeenCalledWith('git_clone_repository', expect.anything())
  })

  it('shows an actionable failure and lets the user retry', async () => {
    boundary.call.mockRejectedValueOnce({
      code: 'message',
      params: { message: 'GitHub CLI request failed: run gh auth login' },
    })
    const view = mount()
    await vi.waitFor(() => expect(view.results.textContent).toContain('gh auth login'))
    expect(view.results.textContent).toContain('操作失败')
    expect(view.results.querySelector('[data-github-retry]')).not.toBeNull()
    expect(view.form.querySelector('[data-github-summary]')!.textContent).toBe('')

    boundary.call.mockResolvedValueOnce(listing)
    view.results.querySelector<HTMLButtonElement>('[data-github-retry]')!.click()
    await vi.waitFor(() => expect(view.results.textContent).toContain('FreshFeel1ng/gitgt'))
    expect(boundary.call).toHaveBeenCalledTimes(2)
    expect(view.form.querySelector('[data-github-summary]')!.textContent).toContain('@FreshFeel1ng')
  })

  it('refreshes on demand and keeps the existing list visible while reloading', async () => {
    const view = await loaded()
    const next = deferred<GitHubRepositoryList>()
    boundary.call.mockReturnValueOnce(next.promise)
    view.refresh.click()
    expect(view.refresh.disabled).toBe(true)
    expect(view.results.textContent).toContain('FreshFeel1ng/gitgt')
    next.resolve({
      ...listing,
      repositories: [
        { ...repositories[0], nameWithOwner: 'FreshFeel1ng/renamed', name: 'renamed' },
      ],
    })
    await vi.waitFor(() => expect(view.results.textContent).toContain('FreshFeel1ng/renamed'))
    expect(view.results.textContent).not.toContain('secret-tool')
    expect(view.refresh.disabled).toBe(false)
  })

  it('ignores responses that arrive after the dialog is gone', async () => {
    const pending = deferred<GitHubRepositoryList>()
    boundary.call.mockReturnValueOnce(pending.promise)
    const view = mount()
    expect(view.results.textContent).toContain('加载中')
    view.dialog.remove()
    pending.resolve(listing)
    await Promise.resolve()
    await Promise.resolve()
    expect(view.results.textContent).not.toContain('FreshFeel1ng/gitgt')
    expect(view.error).not.toHaveBeenCalled()
  })
})
