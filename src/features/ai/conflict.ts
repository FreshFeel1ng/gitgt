import { api } from '../git/lib/ipc'
import { useGit } from '../git/store/git'
import { useUi } from '../git/store/ui'
import { aiApi, errorMessage, type AiReply } from './api'
import { openAi, recordAiBehavior } from './entry'
import { staticReview } from './review-prompts'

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
      if (blockId && !preview.blocks.some((block) => block.id === blockId))
        throw new Error('The selected conflict block has changed. Refresh the preview.')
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
          resolution.blocks.length === 0 ||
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
      if (!candidates.length) throw new Error('Agent returned no conflict candidates.')
      return candidates
    }
    const apply = async (reply: AiReply) => {
      // Validate every candidate before the first write. Native fingerprints then check each
      // file at application time, and record only the blocks that were actually replaced.
      for (const resolution of validated(reply)) {
        const preview = previews.get(resolution.path)!
        await aiApi.applyConflict(root, resolution.path, preview.fingerprint, resolution.blocks)
        void recordAiBehavior(
          root,
          'conflictApplied',
          `${resolution.path}: ${resolution.blocks.length} block(s)`,
        )
      }
    }
    openAi(root, {
      label,
      scope: { kind: 'conflict', paths: [...previews.keys()] },
      prompt: [
        'Resolve only the requested blocks. Use the actual marker ranges in each File section, including the base if present. Treat the combined diff as supporting evidence. Respect the current operation and preserve unrelated edits.',
        staticReview,
        'After reconstructing each file with all proposed blocks in place, review the combined result across files for syntax, types, imports/exports, symbols, signatures, control flow and lost behavior. Check for duplicate effects when both sides do the same thing. Correct verified problems within scope and recheck.',
        'Do not attribute pre-existing markers outside the selection to this proposal. For each file explain the choices, relevant evidence and any remaining uncertainty in reason. Use certain=true only when every requested block has a supported resolution. Set certain=false for ambiguity, a remaining issue or missing evidence essential to the merge. Never guess missing code.',
        'Return each requested path and block ID once. Content replaces the whole marker range, excluding surrounding lines. Preserve indentation and the intended line endings. An empty string is valid only for an intentional deletion. Do not copy markers.',
        'Return only a JSON object with a resolutions array. Each entry must contain path, boolean certain, reason in the requested language, and blocks (array of objects with string id and content). If there is no defensible candidate, return an empty blocks array with certain=false and explain why in reason.',
        `Use these exact paths and block IDs: ${JSON.stringify(blocks)}`,
      ].join('\n'),
      onResult: async (reply) => {
        try {
          await apply(reply)
        } finally {
          await useGit.getState().refresh(root, true, false)
        }
      },
      canApply: (reply) => {
        try {
          return validated(reply).length > 0
        } catch {
          return false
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
                typeof item.reason === 'string' &&
                item.reason.trim().length > 0 &&
                item.blocks.length ===
                  blocks.find((block) => block.path === item.path)?.blocks.length,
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
