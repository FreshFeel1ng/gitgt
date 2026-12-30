import './workspace-github.css'
import { nativeCall } from './lib/api'
import { icon } from './lib/icons'
import { escapeHtml as h } from './lib/settings'
import type { RepositoryKey } from './repository-copy'

export type GitHubRepository = {
  nameWithOwner: string
  name: string
  owner: string
  url: string
  cloneUrl: string
  description: string | null
  visibility: string
  isPrivate: boolean
  isFork: boolean
  isArchived: boolean
  language: string | null
  defaultBranch: string | null
  updatedAt: string | null
  pushedAt: string | null
}

export type GitHubRepositoryList = {
  account: string
  host: string
  limit: number
  repositories: GitHubRepository[]
}

export type GitHubRepositoriesHost = {
  t: (key: RepositoryKey) => string
  show: (
    title: string,
    body: string,
    submit: (form: HTMLFormElement) => Promise<unknown>,
    button: string,
  ) => HTMLFormElement
  close: () => void
  closeLabel: string
  clone: (repository: GitHubRepository) => void
  alive: (form: HTMLFormElement) => boolean
  error: (error: unknown) => void
}

type RepositoryFilter = 'all' | 'private' | 'fork'

function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message
  if (error && typeof error === 'object') {
    const value = error as Record<string, unknown>
    if (typeof value.message === 'string') return value.message
    if (value.params && typeof value.params === 'object') {
      const params = value.params as Record<string, unknown>
      if (typeof params.message === 'string') return params.message
    }
  }
  return String(error ?? '')
}

function formatDate(updatedAt: string | null, pushedAt: string | null): string | null {
  const raw = updatedAt || pushedAt
  if (!raw) return null
  const match = /^(\d{4}-\d{2}-\d{2})/.exec(raw)
  return match ? match[1] : raw
}

export function showGitHubRepositories(host: GitHubRepositoriesHost) {
  const { t } = host
  const form = host.show(
    t('GitHub 仓库'),
    `<div class="github-panel" data-github-panel>
      <div class="github-toolbar">
        <input class="text-input" data-github-search type="search" role="searchbox" placeholder="${h(t('搜索仓库'))}" aria-label="${h(t('搜索仓库'))}" autocomplete="off" spellcheck="false">
        <button type="button" class="button secondary github-refresh" data-github-refresh title="${h(t('刷新'))}" aria-label="${h(t('刷新'))}">${icon('refresh', 15)}<span>${h(t('刷新'))}</span></button>
      </div>
      <div class="github-filters" role="group" aria-label="${h(t('筛选仓库'))}">
        <button type="button" class="github-filter" data-github-filter="all" aria-pressed="true">${h(t('全部'))}</button>
        <button type="button" class="github-filter" data-github-filter="private" aria-pressed="false">${h(t('私有'))}</button>
        <button type="button" class="github-filter" data-github-filter="fork" aria-pressed="false">${h(t('Fork 仓库'))}</button>
      </div>
      <div class="github-summary" data-github-summary></div>
      <div class="github-results" data-github-results role="list"></div>
    </div>`,
    async () => {},
    host.closeLabel,
  )
  form.querySelector<HTMLButtonElement>('button[type="submit"]')!.hidden = true
  const cancel = form.querySelector<HTMLButtonElement>('[data-cancel]')
  if (cancel) cancel.textContent = host.closeLabel
  const heading = form.querySelector('h2')
  if (heading) {
    const header = document.createElement('div')
    header.className = 'github-dialog-heading'
    const close = document.createElement('button')
    close.type = 'button'
    close.className = 'icon-button'
    close.dataset.githubClose = ''
    close.setAttribute('aria-label', host.closeLabel)
    close.title = host.closeLabel
    close.innerHTML = icon('close', 14)
    close.addEventListener('click', host.close)
    heading.before(header)
    header.append(heading, close)
  }
  // The shell closes a dialog on bubble-phase form submission. Searching must never submit it.
  form.addEventListener(
    'submit',
    (event) => {
      event.preventDefault()
      event.stopImmediatePropagation()
    },
    true,
  )
  const dialog = form.closest('dialog')
  dialog?.classList.add('github-dialog')

  const panel = form.querySelector<HTMLElement>('[data-github-panel]')!
  const search = form.querySelector<HTMLInputElement>('[data-github-search]')!
  const refresh = form.querySelector<HTMLButtonElement>('[data-github-refresh]')!
  const summary = form.querySelector<HTMLElement>('[data-github-summary]')!
  const results = form.querySelector<HTMLElement>('[data-github-results]')!
  const filterButtons = form.querySelectorAll<HTMLButtonElement>('[data-github-filter]')

  let data: GitHubRepositoryList | null = null
  let loading = false
  let failure = ''
  let query = ''
  let filter: RepositoryFilter = 'all'
  let requestId = 0
  let rendered: GitHubRepository[] = []

  const visibleRepositories = () => {
    if (!data) return []
    const needle = query.trim().toLocaleLowerCase()
    return data.repositories.filter((repository) => {
      if (filter === 'private' && !repository.isPrivate) return false
      if (filter === 'fork' && !repository.isFork) return false
      if (!needle) return true
      const haystack = `${repository.nameWithOwner} ${repository.description ?? ''} ${repository.language ?? ''}`
      return haystack.toLocaleLowerCase().includes(needle)
    })
  }

  const render = () => {
    if (!host.alive(form)) return
    panel.dataset.loading = String(loading)
    refresh.disabled = loading
    refresh.setAttribute('aria-busy', String(loading))
    for (const button of filterButtons) {
      button.setAttribute('aria-pressed', String(button.dataset.githubFilter === filter))
    }
    summary.innerHTML = data
      ? `<span class="github-account-label">${h(t('GitHub 账号'))}</span><strong class="github-account-login" dir="ltr">@${h(data.account)}</strong><span class="github-count">${visibleRepositories().length}/${data.repositories.length}</span>`
      : ''
    rendered = visibleRepositories()
    if (loading && !data) {
      results.innerHTML = `<div class="github-state" role="status"><span class="github-spinner">${icon('refresh', 16)}</span><span>${h(t('加载中'))}</span></div>`
      return
    }
    if (failure && !data) {
      results.innerHTML = `<div class="github-state github-error" role="alert"><strong>${h(t('操作失败'))}</strong><p>${h(failure)}</p><button type="button" class="button secondary" data-github-retry>${h(t('重试'))}</button></div>`
      return
    }
    if (!data) return
    const banner = failure
      ? `<div class="github-inline-error" role="alert"><span>${h(failure)}</span><button type="button" class="button secondary" data-github-retry>${h(t('重试'))}</button></div>`
      : ''
    if (!rendered.length) {
      const message = data.repositories.length ? t('没有匹配仓库') : t('没有 GitHub 仓库')
      results.innerHTML = `${banner}<div class="github-state" role="status"><span>${h(message)}</span></div>`
      return
    }
    results.innerHTML = `${banner}${rendered
      .map((repository, index) => {
        const visibility = repository.visibility.trim().toUpperCase()
        const visibilityLabel =
          visibility === 'PUBLIC'
            ? t('公开')
            : visibility === 'PRIVATE'
              ? t('私有')
              : visibility === 'INTERNAL'
                ? t('内部')
                : repository.visibility
        const badges = [
          `<span class="github-badge github-visibility" data-visibility="${visibility === 'PRIVATE' ? 'private' : visibility === 'INTERNAL' ? 'internal' : 'public'}">${h(visibilityLabel)}</span>`,
          repository.isFork ? `<span class="github-badge">${h(t('Fork 仓库'))}</span>` : '',
          repository.isArchived
            ? `<span class="github-badge github-archived">${h(t('已归档'))}</span>`
            : '',
        ].join('')
        const description = repository.description
          ? `<p class="github-repo-description" title="${h(repository.description)}">${h(repository.description)}</p>`
          : ''
        const date = formatDate(repository.updatedAt, repository.pushedAt)
        const meta = [
          repository.language
            ? `<span class="github-language">${h(repository.language)}</span>`
            : '',
          date
            ? `<span class="github-updated" title="${h(repository.updatedAt || repository.pushedAt || '')}">${h(t('最近更新'))} ${h(date)}</span>`
            : '',
        ].join('')
        return `<article class="github-repo" role="listitem">
          <div class="github-repo-main">
            <div class="github-repo-title"><strong class="github-repo-name" title="${h(repository.nameWithOwner)}" dir="ltr">${h(repository.nameWithOwner)}</strong>${badges}</div>
            ${description}
            ${meta ? `<div class="github-repo-meta">${meta}</div>` : ''}
          </div>
          <button type="button" class="button secondary github-clone" data-github-clone="${index}">${icon('download', 15)}<span>${h(t('克隆并打开'))}</span></button>
        </article>`
      })
      .join('')}`
  }

  const load = async () => {
    const current = ++requestId
    loading = true
    failure = ''
    render()
    try {
      const result = await nativeCall<GitHubRepositoryList>('git_github_repositories')
      if (!host.alive(form) || current !== requestId) return
      data = result
      loading = false
      render()
    } catch (error) {
      if (!host.alive(form) || current !== requestId) return
      loading = false
      failure = errorMessage(error)
      render()
    }
  }

  search.addEventListener('input', () => {
    query = search.value
    render()
  })
  for (const button of filterButtons) {
    button.addEventListener('click', () => {
      const value = button.dataset.githubFilter
      if (value === 'all' || value === 'private' || value === 'fork') {
        filter = value
        render()
      }
    })
  }
  refresh.addEventListener('click', () => {
    if (!loading) void load()
  })
  results.addEventListener('click', (event) => {
    const target = event.target instanceof Element ? event.target : null
    const retry = target?.closest<HTMLButtonElement>('[data-github-retry]')
    if (retry) {
      if (!loading) void load()
      return
    }
    const clone = target?.closest<HTMLButtonElement>('[data-github-clone]')
    if (!clone) return
    const repository = rendered[Number(clone.dataset.githubClone)]
    if (repository) host.clone(repository)
  })
  void load()
}
