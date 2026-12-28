import { expect, it, vi } from 'vitest'
import { api } from '../git/lib/ipc'
import { resolveWithAi } from './conflict'
import { takeAiTask } from './entry'

it('reviews the combined candidate within the requested blocks and requires confirmation for unresolved risks', async () => {
  const root = '/conflict-review'
  const paths = ['src/reader.ts', 'src/writer.ts']
  vi.spyOn(api, 'gitConflictPreview').mockResolvedValue({
    fingerprint: 'snapshot',
    blocks: [
      { id: 'one', before: '', ours: 'read()', theirs: 'write()', startLine: 3, endLine: 7 },
    ],
    trailing: '',
    truncated: false,
  })
  try {
    for (const targets of [paths, paths.slice(0, 1)]) {
      await resolveWithAi(root, targets, 'AI 处理', targets.length === 1 ? 'one' : undefined)
      const task = takeAiTask(root)!
      expect(task.scope.paths).toEqual(targets)
      expect(task.prompt).toContain('check the combined result across files')
      expect(task.prompt).toContain('imports/exports')
      expect(task.prompt).toContain('lost behavior')
      expect(task.prompt).toContain('static inspection only')
      expect(task.prompt).toContain('certain=false')
      const resolutions = targets.map((path) => ({
        path,
        certain: true,
        reason: 'Both calls are independently required.',
        blocks: [{ id: 'one', content: 'read(); write()' }],
      }))
      const autoApply = () =>
        task.autoApply!({ text: JSON.stringify({ resolutions }), recovered: false })
      expect(autoApply()).toBe(true)
      expect(task.canApply!({ text: '{"resolutions":[]}', recovered: false })).toBe(false)
      expect(task.canApply!({ text: 'Not enough evidence', recovered: false })).toBe(false)
      expect(task.prompt).toContain('For identical or independent edits, merge directly')
      expect(task.prompt).toContain('For interacting changes')
      expect(task.prompt).toContain('all requested blocks are resolved')
      expect(task.prompt).not.toMatch(/every changed hunk|one-line edits|try to disprove/)
      resolutions[0].reason = ' '
      expect(autoApply()).toBe(false)
      resolutions[0].reason = 'Both calls are needed.'
      resolutions[0].certain = false
      expect(autoApply()).toBe(false)
    }
  } finally {
    vi.restoreAllMocks()
  }
})
