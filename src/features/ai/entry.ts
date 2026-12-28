import type { AiScope, AiReply, AiContext, AiBehaviorKind } from './api'
import { translate, type Key } from '../../i18n'
import type { Locale } from '../../shared/locale'
import { useSyncExternalStore } from 'react'
import { detectedAgents, isAiAvailable, subscribeAgents } from './availability'
import { useSettings } from '../git/store/settings'

export function useAiAvailable() {
  const settings = useSettings((state) => state.ai)
  const agents = useSyncExternalStore(subscribeAgents, detectedAgents)
  return isAiAvailable(settings, agents)
}

export type AiTask = {
  label: string
  scope: AiScope
  prompt: string
  onResult?: (reply: AiReply, context: AiContext) => void | Promise<void>
  autoApply?: (reply: AiReply) => boolean
  canApply?: (reply: AiReply) => boolean
  conversation?: boolean
  carryHistory?: boolean
  review?: 'risk' | 'compare' | 'result' | 'excerpt'
}
const pendingBehaviors = new Map<string, Promise<void>>()
/** Only observed UI/write outcomes are recorded. Git operations never wait for AI persistence. */
export function recordAiBehavior(root: string, kind: AiBehaviorKind, detail: string) {
  const pending = (pendingBehaviors.get(root) ?? Promise.resolve())
    .then(async () => {
      if (!isAiAvailable(useSettings.getState().ai, detectedAgents())) return
      const { aiApi } = await import('./api')
      await aiApi.recordBehavior(root, kind, detail.slice(0, 4096))
    })
    .catch(() => {
      // The completed Git/editor operation stays successful if optional AI storage fails.
    })
  pendingBehaviors.set(root, pending)
  void pending.finally(() => {
    if (pendingBehaviors.get(root) === pending) pendingBehaviors.delete(root)
  })
  return pending
}
export const flushAiBehaviors = (root: string) => pendingBehaviors.get(root)
export type AiActionDraft = { label: string; task: (prompt: string) => AiTask | null }
const actionDrafts = new Map<string, AiActionDraft>()
const AI_ACTION_DRAFT_EVENT = 'gitgt:ai-action-draft'
export function bindAiActionDraft(root: string, draft: AiActionDraft) {
  actionDrafts.set(root, draft)
  window.dispatchEvent(new Event(AI_ACTION_DRAFT_EVENT))
  return () => {
    if (actionDrafts.get(root) === draft) clearAiActionDraft(root)
  }
}
export function clearAiActionDraft(root: string) {
  if (actionDrafts.delete(root)) window.dispatchEvent(new Event(AI_ACTION_DRAFT_EVENT))
}
export function useAiActionDraft(root: string) {
  return useSyncExternalStore(
    (listener) => {
      window.addEventListener(AI_ACTION_DRAFT_EVENT, listener)
      return () => window.removeEventListener(AI_ACTION_DRAFT_EVENT, listener)
    },
    () => actionDrafts.get(root),
  )
}
const awaiting = new Map<string, AiTask | null>()
const automatic = new Map<string, () => void>()
export type AiAttachment = { scope: AiScope; label: string }
const attachments = new Map<string, AiAttachment[]>()
const background = new Map<string, string>()
const foreground = new Map<string, { id: string; kind: AiScope['kind'] }>()
export const AI_ATTACH_EVENT = 'gitgt:ai-attach'
export const AI_BUSY_EVENT = 'gitgt:ai-busy'
export function attachAi(root: string, scope: AiScope, label: string) {
  const current = attachments.get(root) ?? []
  const key = JSON.stringify(scope)
  if (!current.some((item) => JSON.stringify(item.scope) === key)) {
    attachments.set(root, [...current, { scope, label: label.slice(0, 2048) }].slice(-32))
    while (attachments.size > 32) attachments.delete(attachments.keys().next().value!)
  }
  openAi(root)
  window.dispatchEvent(new CustomEvent(AI_ATTACH_EVENT, { detail: root }))
}
export function aiAttachments(root: string) {
  return attachments.get(root) ?? []
}
export function removeAiAttachment(root: string, index: number) {
  const current = aiAttachments(root).filter((_, i) => i !== index)
  if (current.length) attachments.set(root, current)
  else attachments.delete(root)
  window.dispatchEvent(new CustomEvent(AI_ATTACH_EVENT, { detail: root }))
}
export function consumeAiAttachments(root: string, sent: readonly AiAttachment[]) {
  const keys = new Set(sent.map((item) => JSON.stringify(item.scope)))
  const remaining = aiAttachments(root).filter((item) => !keys.has(JSON.stringify(item.scope)))
  if (remaining.length) attachments.set(root, remaining)
  else attachments.delete(root)
  window.dispatchEvent(new CustomEvent(AI_ATTACH_EVENT, { detail: root }))
}
export function clearAiAttachments(root: string) {
  attachments.delete(root)
  window.dispatchEvent(new CustomEvent(AI_ATTACH_EVENT, { detail: root }))
}
export function setAiBackground(root: string, id: string, running: boolean) {
  if (running) background.set(root, id)
  else if (background.get(root) === id) background.delete(root)
  window.dispatchEvent(new CustomEvent(AI_BUSY_EVENT, { detail: root }))
}
export const aiBackground = (root: string) => background.has(root)
export const aiForegroundActive = (root: string) => foreground.has(root)
export function setAiForeground(root: string, id: string, kind: AiScope['kind'] | null) {
  if (kind) {
    foreground.set(root, { id, kind })
    automatic.get(root)?.()
  } else if (foreground.get(root)?.id === id) foreground.delete(root)
  window.dispatchEvent(new CustomEvent(AI_BUSY_EVENT, { detail: root }))
}
export function useAiRunning(root: string, kind: AiScope['kind']) {
  return useSyncExternalStore(
    (listener) => {
      window.addEventListener(AI_BUSY_EVENT, listener)
      return () => window.removeEventListener(AI_BUSY_EVENT, listener)
    },
    () => foreground.get(root)?.kind === kind,
  )
}
export function useAiBusy(root: string) {
  return useSyncExternalStore(
    (listener) => {
      window.addEventListener(AI_BUSY_EVENT, listener)
      return () => window.removeEventListener(AI_BUSY_EVENT, listener)
    },
    () => foreground.has(root) || background.has(root),
  )
}
const locations = new Map<string, { path: string; line: number }>()
export const AI_EVENT = 'gitgt:ai-task'
export const AI_LOCATE_EVENT = 'gitgt:ai-locate'
export const aiLabel = (locale: string, key: Key, params?: Record<string, string>) =>
  translate((useSettings.getState().locale || locale) as Locale, key, params)
export function openAi(root: string, task: AiTask | null = null) {
  if (task || !awaiting.has(root)) awaiting.set(root, task)
  while (awaiting.size > 32) awaiting.delete(awaiting.keys().next().value!)
  window.dispatchEvent(new CustomEvent(AI_EVENT, { detail: root }))
}
export function takeAiTask(root: string) {
  const task = awaiting.get(root)
  awaiting.delete(root)
  return task
}
export function locateAiFile(root: string, path: string, line: number) {
  locations.set(root, { path, line })
  while (locations.size > 32) locations.delete(locations.keys().next().value!)
  window.dispatchEvent(new CustomEvent(AI_LOCATE_EVENT, { detail: root }))
}
export function takeAiLocation(root: string) {
  const location = locations.get(root)
  locations.delete(root)
  return location
}
export function bindAutomatic(root: string, cancel: () => void) {
  automatic.set(root, cancel)
  return () => {
    if (automatic.get(root) === cancel) automatic.delete(root)
  }
}
function reviewTarget(scope: AiScope): string {
  if (scope.kind === 'branch') return scope.revision || '当前分支'
  if (scope.kind === 'selection' && scope.items?.length)
    return scope.items.map(reviewTarget).join('、')
  if (scope.paths?.length)
    return (
      (scope.revision ? `提交 ${scope.revision.slice(0, 12)} 的` : '') +
      `文件 ${scope.paths.join(', ')}`
    )
  return scope.revision
    ? `提交 ${scope.revision.slice(0, 12)}`
    : scope.kind === 'staged'
      ? '暂存区全部文件'
      : scope.kind === 'changes'
        ? '工作区全部变更'
        : '当前选中范围'
}

export function reviewAi(root: string, scope: AiScope, label: string, review?: 'risk' | 'compare') {
  const target = reviewTarget(scope)
  const prompt =
    review === 'risk'
      ? `检查${target}的提交风险。只检查暂存差异，排除未暂存改动和既有问题。若改动使既有问题成为新的可触发路径，说明触发条件的变化。逐个文件和变更块复核代码逻辑、语法、类型、导入导出和功能回归，包括微小改动。检查接口、边界、错误处理、配置、兼容性和安全性。每个问题给出文件、可核实的行号或符号、触发条件、实际影响和最小修复建议。发现风险或上下文不足时请用户确认，明确哪些只是待核实项。`
      : review === 'compare'
        ? `对比当前分支与 ${target}，按左右标记分别说明独有提交，区分提交历史和最终代码差异。仅根据实际差异说明合并时需要核实的行为，不把同一文件的修改直接判为冲突。`
        : `总结${target}，按选定范围说明改动目的、主要变化和影响。用文件或提交举证，区分提交描述与实际差异。多次修改同一功能时说明最终效果，标明无法确认的部分。`
  openAi(root, { label, scope, review, prompt: `${prompt}只读分析，不执行修改。` })
}

export function explainAiExcerpt(root: string, scope: AiScope, label: string, selection: string) {
  const excerpt = selection.slice(0, 24000)
  openAi(root, {
    label,
    scope,
    review: 'excerpt',
    prompt: `解释${reviewTarget(scope)}的选中片段，区分新增、删除和上下文行。只分析此片段，其他差异仅用于核对。说明实际行为和有证据的问题，不推断未展示的实现。只读分析，不执行修改。\n${excerpt}${excerpt.length < selection.length ? '\n[片段已截断]' : ''}`,
  })
}

export function resultSummaryAi(root: string, scope: AiScope, label: string) {
  const target = reviewTarget(scope)
  openAi(root, {
    label,
    scope,
    review: 'result',
    carryHistory: true,
    prompt: `对${target}做一份 AI 工作结果总结。根据 GitGT 实际行为记录区分已采纳、仅建议、执行失败和待确认的事项，核对当前差异。草稿回填不代表保存、运行或提交。缺少记录时说明无法确认，不推断改动作者。只列有依据的风险、建议和后续待办。只读分析，不执行修改。`,
  })
}
