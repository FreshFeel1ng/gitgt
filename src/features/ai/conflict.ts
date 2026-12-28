import { api } from '../git/lib/ipc'
import { useGit } from '../git/store/git'
import { useUi } from '../git/store/ui'
import { aiApi, errorMessage, type AiReply } from './api'
import { openAi, recordAiBehavior } from './entry'

type Resolution = {
  path: string
  blocks: { id: string; content: string }[]
  certain: boolean
  reason?: string
}
function resolutions(reply: AiReply): Resolution[] {
  const parsed: unknown = JSON.parse(reply.text.trim().replace(/^\x60{3}[^\n]*\n|\n\x60{3}$/g, ''))
  if (
    !parsed ||
    typeof parsed !== 'object' ||
    !('resolutions' in parsed) ||
    !Array.isArray(parsed.resolutions)
  )
    throw new Error('Agent did not return valid conflict candidates.')
  return parsed.resolutions
}
export async function resolveWithAi(
  root: string,
  paths: string[],
  label: string,
  blockId?: string,
) {
  try {
    const previews = new Map<string, Awaited<ReturnType<typeof api.gitConflictPreview>>>()
    const alreadyResolved: string[] = []
    for (const path of paths.slice(0, 32)) {
      const preview = await api.gitConflictPreview(root, path, crypto.randomUUID())
      if (!preview.truncated && preview.blocks.length) previews.set(path, preview)
      else if (!preview.truncated) alreadyResolved.push(path)
    }
    if (alreadyResolved.length) await useGit.getState().markResolved(root, alreadyResolved)
    if (!previews.size) return
    const blocks = [...previews].map(([path, preview]) => ({
      path,
      blocks: preview.blocks
        .filter((block) => !blockId || block.id === blockId)
        .map((block) => ({ id: block.id, startLine: block.startLine, endLine: block.endLine })),
    }))
    const validated = (reply: AiReply) => {
      const candidates = resolutions(reply)
      const seen = new Set<string>()
      for (const resolution of candidates) {
        const preview = previews.get(resolution.path)
        if (
          !preview ||
          seen.has(resolution.path) ||
          !Array.isArray(resolution.blocks) ||
          new Set(resolution.blocks.map((block) => block.id)).size !== resolution.blocks.length ||
          resolution.blocks.some(
            (block) =>
              typeof block.content !== 'string' ||
              !preview.blocks.some(
                (existing) => existing.id === block.id && (!blockId || blockId === block.id),
              ),
          )
        )
          throw new Error('Agent returned a candidate outside the selected conflict.')
        seen.add(resolution.path)
      }
      return candidates
    }
    const apply = async (reply: AiReply) => {
      // Validate every candidate before the first write. Native fingerprints then check each
      // file at application time, and record only the blocks that were actually replaced.
      for (const resolution of validated(reply)) {
        const preview = previews.get(resolution.path)!
        if (resolution.blocks.length) {
          await aiApi.applyConflict(root, resolution.path, preview.fingerprint, resolution.blocks)
          void recordAiBehavior(
            root,
            'conflictApplied',
            `${resolution.path}: ${resolution.blocks.length} block(s)`,
          )
        }
      }
    }
    openAi(root, {
      label,
      scope: { kind: 'conflict', paths: [...previews.keys()] },
      prompt: [
        'Resolve only the requested conflict blocks. Read the surrounding code, both sides and the base when available. Trace the affected callers and dependencies in the available read-only project context. Preserve the intended behavior of both sides, unrelated edits and business rules.',
        'After drafting all requested resolutions, review the combined result across files before returning it. Check for remaining markers in the requested blocks, syntax and type errors, missing or duplicate imports/exports, unresolved symbols, mismatched signatures, broken control flow and lost behavior. Compare both sides for regressions, including error handling and edge cases. Correct problems within the selected blocks and review again.',
        'Use static inspection only. Do not execute commands, tests or scripts, or edit the worktree. In each reason, briefly describe the preserved behavior, checks and any remaining uncertainty. Never claim a build or test passed without evidence.',
        'Set certain=false for affected files if a decision is ambiguous, a regression or validation issue remains, or the available context is insufficient to assess correctness. Explain the options and any follow-up checks. Do not expand the edit scope.',
        'Return JSON only: {"resolutions":[{"path":"path","certain":true,"reason":"explanation","blocks":[{"id":"block id","content":"merged text replacing the entire marker block"}]}]}.',
        `Use these exact paths and block IDs: ${JSON.stringify(blocks)}`,
      ].join('\n'),
      onResult: async (reply) => {
        try {
          await apply(reply)
        } finally {
          await useGit.getState().refresh(root, true, false)
        }
      },
      autoApply: (reply) => {
        try {
          const items = validated(reply)
          return (
            items.length === blocks.length &&
            items.every(
              (item) =>
                item.certain === true &&
                item.blocks.length ===
                  blocks.find((block) => block.path === item.path)?.blocks.length &&
                item.blocks.length > 0,
            )
          )
        } catch {
          return false
        }
      },
    })
  } catch (error) {
    useUi.getState().toast(errorMessage(error), 'error')
  }
}
