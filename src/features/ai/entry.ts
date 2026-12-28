import type { AiScope, AiReply, AiContext, AiBehaviorKind } from './api'
import { translate, type Key } from '../../i18n'
import type { Locale } from '../../shared/locale'
import type { AiTaskKind } from './preferences'
import { useSyncExternalStore } from 'react'
import { detectedAgents, isAiAvailable, subscribeAgents } from './availability'
import { useSettings } from '../git/store/settings'

export function useAiAvailable() {
  const settings = useSettings((state) => state.ai)
  const agents = useSyncExternalStore(subscribeAgents, detectedAgents)
  return isAiAvailable(settings, agents)
}

export type AiTask = {
  task?: AiTaskKind
  label: string
  scope: AiScope
  prompt: string
  onResult?: (reply: AiReply, context: AiContext) => void | Promise<void>
  autoApply?: (reply: AiReply) => boolean
  canApply?: (reply: AiReply) => boolean
  conversation?: boolean
  carryHistory?: boolean
  review?: 'risk' | 'compare' | 'check' | 'excerpt'
}
export function taskKind(task: AiTask): AiTaskKind {
  if (task.task) return task.task
  if (task.review && task.review !== 'excerpt') return task.review
  switch (task.scope.kind) {
    case 'chat':
    case 'error':
    case 'conflict':
    case 'action':
    case 'commitDraft':
    case 'assistant':
      return task.scope.kind
    default:
      return 'summary'
  }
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
function setAttachments(root: string, items: AiAttachment[]) {
  if (items.length) {
    attachments.set(root, items.slice(-32))
    while (attachments.size > 32) attachments.delete(attachments.keys().next().value!)
  } else attachments.delete(root)
  window.dispatchEvent(new CustomEvent(AI_ATTACH_EVENT, { detail: root }))
}
export function attachAi(root: string, scope: AiScope, label: string) {
  const current = attachments.get(root) ?? []
  const key = JSON.stringify(scope)
  if (!current.some((item) => JSON.stringify(item.scope) === key)) {
    setAttachments(root, [...current, { scope, label: label.slice(0, 2048) }])
  }
  openAi(root)
}
export function aiAttachments(root: string) {
  return attachments.get(root) ?? []
}
export function removeAiAttachment(root: string, index: number) {
  setAttachments(
    root,
    aiAttachments(root).filter((_, i) => i !== index),
  )
}
export function consumeAiAttachments(root: string, sent: readonly AiAttachment[]) {
  if (!sent.length) return
  setAttachments(
    root,
    aiAttachments(root).filter((item) => !sent.includes(item)),
  )
}
export function restoreAiAttachments(root: string, sent: AiAttachment[]) {
  if (!sent.length || attachments.has(root)) return
  setAttachments(root, sent)
}
export function clearAiAttachments(root: string) {
  setAttachments(root, [])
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
function subscribeBusy(listener: () => void) {
  window.addEventListener(AI_BUSY_EVENT, listener)
  return () => window.removeEventListener(AI_BUSY_EVENT, listener)
}
export function useAiForeground(root: string) {
  return useSyncExternalStore(subscribeBusy, () => aiForegroundActive(root))
}
export function useAiRunning(root: string, kind: AiScope['kind']) {
  return useSyncExternalStore(subscribeBusy, () => foreground.get(root)?.kind === kind)
}
export function useAiBusy(root: string) {
  return useSyncExternalStore(subscribeBusy, () => foreground.has(root) || background.has(root))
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
  openAi(root, reviewTask(scope, label, review))
}
export function reviewTask(scope: AiScope, label: string, review?: 'risk' | 'compare'): AiTask {
  const target = reviewTarget(scope)
  const prompt =
    review === 'risk'
      ? `检查${target}的提交风险。只关注暂存差异引入的问题，或因此新增的触发路径。先判断实际影响，按需核对代码逻辑、语法、类型、导入导出和功能回归。只列有依据的问题，给出位置、触发条件、影响和最小修复建议。存在实质风险或关键证据缺失时请用户确认。`
      : review === 'compare'
        ? `对比当前分支与 ${target}，只说明两端实际差异及其影响。按功能合并重复变化，跳过共同内容和无关历史。独有提交只作背景，优先报告有依据的合并风险。差异很小时用一句话说明。`
        : `总结${target}，说明改动目的、主要变化和实际影响，合并重复改动。以差异为准，必要时引用文件或提交。`
  return { label, scope, review, prompt: `${prompt}只读分析，不执行修改。` }
}

export function explainAiExcerpt(root: string, scope: AiScope, label: string, selection: string) {
  const excerpt = selection.slice(0, 24000)
  openAi(root, {
    label,
    scope,
    review: 'excerpt',
    prompt: `解释${reviewTarget(scope)}的选中片段，只分析此片段，说明新增和删除如何改变行为。其他差异仅作背景，避免推断未展示的实现。只读分析，不执行修改。\n${excerpt}${excerpt.length < selection.length ? '\n[片段已截断]' : ''}`,
  })
}

export function checkAi(root: string, scope: AiScope, label: string) {
  const target = reviewTarget(scope)
  openAi(root, {
    label,
    scope,
    review: 'check',
    carryHistory: true,
    prompt: `检查${target}是否存在实际问题或遗漏。结合当前差异和 GitGT 实际行为记录，核对已采纳的修改、失败的操作及仍待确认的事项。只列有依据的问题及建议，没有问题时简短说明。草稿回填不代表保存、运行或提交，缺少记录时不推断改动作者。只读分析，不执行修改。`,
  })
}
