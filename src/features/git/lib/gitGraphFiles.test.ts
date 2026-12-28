import { expect, it } from 'vitest'
import {
  gitCommitDay,
  gitFileRows,
  gitFileRowKey,
  gitFileRowPadding,
  gitFileTreeMinWidth,
} from './gitGraphFiles'
const files = [
  { path: 'src/z.ts', status: 'M' },
  { path: 'README.md', status: 'A' },
  { path: 'src/a.ts', status: 'D' },
]
it('sorts the displayed names and builds folders from only the loaded files', () => {
  expect(gitFileRows(files, false, new Set(), 'en').map((row) => row.path)).toEqual([
    'README.md',
    'src/a.ts',
    'src/z.ts',
  ])
  const tree = gitFileRows(files, true, new Set(), 'en')
  expect(tree.map((row) => [row.path, row.depth])).toEqual([
    ['src', 0],
    ['src/a.ts', 1],
    ['src/z.ts', 1],
    ['README.md', 0],
  ])
  expect(tree[1].file?.status).toBe('D')
  expect(gitFileRows(files, true, new Set(['src']), 'en').map((row) => row.path)).toEqual([
    'src',
    'README.md',
  ])
})
it('retains both sides of file and directory replacements regardless of order or nesting', () => {
  for (const path of ['src', 'a/中文/old.name']) {
    for (const status of ['D', 'A']) {
      const file = { path, status }
      const child = { path: `${path}/file.ts`, status: status === 'D' ? 'A' : 'D' }
      for (const items of [
        [file, child],
        [child, file],
      ]) {
        const rows = gitFileRows(items, true, new Set(), 'en')
        const keys = rows.map((row) => gitFileRowKey(row.path, row.file))
        expect(new Set(keys).size).toBe(rows.length)
        expect(rows.flatMap((row) => row.file ?? [])).toEqual([child, file])
        const collapsed = gitFileRows(items, true, new Set([path]), 'en')
        expect(collapsed.flatMap((row) => row.file ?? [])).toEqual([file])
      }
    }
  }
})
it('uses local calendar days across month boundaries rather than elapsed hours', () => {
  const now = new Date(2026, 11, 1, 0, 5)
  expect(gitCommitDay(new Date(2026, 11, 1, 0, 1).getTime() / 1000, now)).toBe('today')
  expect(gitCommitDay(new Date(2026, 10, 30, 0, 1).getTime() / 1000, now)).toBe('yesterday')
  expect(gitCommitDay(new Date(2026, 10, 29, 23, 59).getTime() / 1000, now)).toBeNull()
})

it('reserves tree scroll width for the deepest expanded row and shrinks again after collapse', () => {
  for (const depth of [1, 5, 25, 100]) {
    const path = Array.from({ length: depth }, (_, i) => `d${i}`).join('/') + '/file.ts'
    const items = [{ path, status: 'M' }]
    const rows = gitFileRows(items, true, new Set(), 'en')
    expect(rows.at(-1)?.depth).toBe(depth)
    const expanded = gitFileTreeMinWidth(rows, 88)
    expect(expanded).toContain(`${gitFileRowPadding(depth) + 88}px`)
    const collapsed = gitFileRows(items, true, new Set(['d0']), 'en')
    expect(gitFileTreeMinWidth(collapsed, 88)).toContain(`${gitFileRowPadding(0) + 88}px`)
  }
  expect(gitFileTreeMinWidth([], 88)).toBeUndefined()
})
