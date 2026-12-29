import { expect, it, vi } from 'vitest'
import { api } from '../lib/ipc'
import { disposeTaskEvents, useTaskStore } from './tasks'

vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }))

it('keeps a new project task result when an earlier view queued listener disposal', async () => {
  const task = { id: 'build', label: 'Build', command: 'build', source: 'Git' }
  const tasks = useTaskStore.getState()
  vi.spyOn(api, 'taskRun').mockResolvedValue(undefined)
  try {
    const previous = await tasks.run('/first', task)
    disposeTaskEvents()
    tasks.finish(previous, 0, true)
    const next = await tasks.run('/next', task)
    tasks.append(next, 'done')
    tasks.finish(next, 0, true)
    await Promise.resolve()
    expect(useTaskStore.getState().executions[next]).toMatchObject({
      root: '/next',
      output: 'done',
      status: 'success',
    })
    const current = useTaskStore.getState()
    tasks.append('other-window', 'output')
    tasks.finish('other-window', 0, true)
    expect(useTaskStore.getState()).toBe(current)
  } finally {
    disposeTaskEvents()
    vi.restoreAllMocks()
  }
})
