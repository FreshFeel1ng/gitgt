import { useCallback, useLayoutEffect, useRef, useState } from 'react'
import { SAVED_SEARCH_LIMITS } from '../../../shared/saved-searches'
import { trimGitGraphPages } from './gitGraphState'
import { api, errorCode, errorText, type GitGraphPage, type GitGraphQuery } from './ipc'
import { lightMemory } from './memoryBudget'

type CodePage = GitGraphPage & { layoutFiltered: true; layoutAscending: false }
type Direction = 'start' | 'previous' | 'more'
type Results = {
  pages: CodePage[]
  loading: Direction | false
  error: string
  search: string
  regex: boolean
}
const pageSize = 10

/** Only explicit submission and paging gestures can start a pickaxe read. */
export function useGitCodeSearch(
  root: string,
  context: string,
  filters: Pick<
    GitGraphQuery,
    'scope' | 'branch' | 'remote' | 'relatedRemotes' | 'remoteTags' | 'remoteSource'
  >,
) {
  const [draft, setDraft] = useState<string | null>(null)
  const [regex, setRegex] = useState(false)
  const [results, setResults] = useState<Results | null>(null)
  const request = useRef('')
  const [recent, setRecent] = useState<string[]>([])
  useLayoutEffect(() => {
    setRecent((old) => (old.length ? [] : old))
  }, [root])
  const cancel = useCallback(() => {
    if (!request.current) return
    void api.gitCancelRead(request.current).catch(() => {})
    request.current = ''
  }, [])
  const reset = useCallback(() => {
    cancel()
    setResults(null)
  }, [cancel])
  useLayoutEffect(() => {
    reset()
    return cancel
  }, [context, cancel, reset])

  const stop = () => {
    cancel()
    setResults((old) => (old?.pages.length ? { ...old, loading: false, error: '' } : null))
  }
  const change = (value: string | null, expression = regex) => {
    if (!value?.trim()) reset()
    else if (request.current || results?.error) stop()
    setDraft(value)
    setRegex(value === null ? false : expression)
  }
  const matchesDraft = results?.search === draft && results.regex === regex
  const run = async (direction: Direction) => {
    if (!draft?.trim() || request.current) return
    if (direction !== 'start' && !matchesDraft) return
    const pages = direction === 'start' ? [] : (results?.pages ?? [])
    const first = pages[0],
      last = pages.at(-1)
    if ((direction === 'more' && !last?.hasMore) || (direction === 'previous' && !first?.offset))
      return
    const offset =
      direction === 'previous'
        ? Math.max(0, first.offset - pageSize)
        : last
          ? last.offset + last.commits.length
          : 0
    const id = `code-search:${crypto.randomUUID()}`
    request.current = id
    if (direction === 'start') {
      // Code fragments stay in this view only. Preserve case and whitespace for literal searches.
      setRecent((old) =>
        [draft, ...old.filter((value) => value !== draft)].slice(0, SAVED_SEARCH_LIMITS.recent),
      )
    }
    const query = { search: draft, regex }
    setResults({
      ...(results ?? query),
      pages: results?.pages ?? [],
      loading: direction,
      error: '',
    })
    try {
      const data = await api.gitCodeSearch(
        root,
        id,
        {
          ...filters,
          search: draft,
          offset,
          snapshot: first?.snapshot ?? null,
          light: lightMemory(),
          limit: pageSize,
          ascending: false,
        },
        regex,
      )
      if (request.current !== id) return
      const page: CodePage = {
        ...data,
        // Snapshot continuations omit branch options. Share the original list
        // across resident pages so evicting the first page keeps the picker intact.
        branches: first?.branches ?? data.branches,
        layoutAscending: false,
        layoutFiltered: true,
      }
      const next =
        direction === 'previous'
          ? trimGitGraphPages([page, ...pages], 'start')
          : trimGitGraphPages([...pages, page])
      setResults({ ...query, pages: next, loading: false, error: '' })
      return true
    } catch (error) {
      if (request.current !== id) return
      if (errorCode(error) === 'git.readCancelled') {
        setResults(results?.pages.length ? { ...results, loading: false } : null)
      } else setResults({ ...query, pages, loading: false, error: errorText(error) })
    } finally {
      if (request.current === id) request.current = ''
    }
  }
  return { draft, regex, results, recent, matchesDraft, change, run, stop, reset }
}
