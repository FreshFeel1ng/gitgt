import { invalidateModels, knownUnavailable } from './availability'
import { Channel, invoke } from '@tauri-apps/api/core'
import { translate } from '../../i18n'
import { normalizeLocale } from '../../shared/locale'
import { supportsAiProvider, type AiRoute, type AiTaskKind } from './preferences'

export type AgentInfo = {
  id: string
  name: string
  installed: boolean
  supported: boolean
  version: string
}
export type AgentModel = {
  id: string
  label: string
  efforts: string[]
  contextWindow?: number
  configured?: boolean
  isDefault?: boolean
}
export type AiScope = {
  kind:
    | 'staged'
    | 'changes'
    | 'commitDraft'
    | 'conflict'
    | 'commit'
    | 'branch'
    | 'selection'
    | 'chat'
    | 'error'
    | 'action'
    | 'assistant'
    | 'assistantGuard'
  paths?: string[]
  revision?: string
  parent?: string
  items?: AiScope[]
}
export type AiContext = {
  fingerprint: string
  draftFingerprint?: string
  branchMatch?: 'commit' | 'tree'
  estimatedTokens: number
  carryTokens?: number
  large: boolean
  truncated: boolean
  omitted?: boolean
  cacheable?: boolean
}
type Usage = {
  input: number
  output: number
  cached: number
  cacheWrite?: number
  reasoning?: number
}
type ContextUsage = { used: number; window?: number | null; estimated: boolean }
export type AiReply = {
  text: string
  usage?: Usage
  recovered: boolean
  context?: ContextUsage
  historySaved?: boolean
  history?: AiHistory
}
export type AiMessage = { role: string; text: string; at: number; usage?: Usage }
export type AiBehaviorKind =
  'commitDraftAccepted' | 'actionDraftFilled' | 'conflictApplied' | 'patchApplied' | 'applyFailed'
export type AiHistory = {
  messages: AiMessage[]
  context?: ContextUsage | null
  selection?: AiRoute | null
  contextRoute?: AiRoute | null
  usage: { day: number; usage: Usage; tasks: number; unknownTasks?: number }[]
}
export type AiRequest = {
  task?: AiTaskKind
  inheritChat?: boolean
  id: string
  root: string | null
  route: AiRoute
  scope: AiScope
  prompt: string
  label: string
  fingerprint: string
  full: boolean
  conversation: boolean
  carryHistory?: boolean
  providerConfig?: {
    id: string
    agent: string
    agents?: string[]
    baseUrl: string
    apiKey: string
  }
}

export const aiApi = {
  detect: () => invoke<AgentInfo[]>('ai_detect'),
  models: (route: AiRoute) => invoke<AgentModel[]>('ai_models', { route }),
  secret: (id: string, key: string) => invoke<void>('ai_secret_set', { id, key }),
  context: (
    root: string,
    scope: AiScope,
    requestId: string,
    background = false,
    carryHistory = !background,
  ) => invoke<AiContext>('ai_context', { root, scope, requestId, background, carryHistory }),
  history: (root: string) => invoke<AiHistory>('ai_history', { root }),
  recordBehavior: (root: string, kind: AiBehaviorKind, detail: string) =>
    invoke<void>('ai_record_behavior', { root, kind, detail }),
  compact: (root: string) => invoke<AiHistory>('ai_compact', { root }),
  clear: (root: string) => invoke<void>('ai_clear', { root }),
  cancel: (id: string) => invoke<void>('ai_cancel', { id }),
  applyPatch: (root: string, scope: AiScope, fingerprint: string, patch: string) =>
    invoke<void>('ai_apply_patch', { root, scope, fingerprint, patch }),
  applyConflict: (
    root: string,
    rel: string,
    fingerprint: string,
    replacements: { id: string; content: string }[],
  ) => invoke<void>('git_apply_ai_conflict', { root, rel, fingerprint, replacements }),
  run: (request: AiRequest, onText: (text: string, reset?: boolean) => void = () => {}) => {
    if (
      ((request.route.provider || request.providerConfig) &&
        !supportsAiProvider(request.route.agent)) ||
      (request.task && knownUnavailable(request.route.agent))
    ) {
      if (request.root) void aiApi.cancel(request.id).catch(() => {})
      return Promise.reject({ code: 'ai.taskUnavailable' })
    }
    const events = new Channel<{ text: string; reset?: boolean }>()
    events.onmessage = (event) => onText(event.text, event.reset)
    return invoke<AiReply>('ai_run', { request, events }).catch((error) => {
      if (!request.route.provider && error?.code === 'ai.modelUnavailable') invalidateModels()
      throw error
    })
  },
}

const diagnostics = {
  'ai.taskUnavailable': '选择其他任务模型',
  'ai.targetChanged': '操作目标已变化',
  'ai.busy': '当前项目已有 AI 任务',
  'ai.capacity': 'AI 任务已达并发上限',
  'ai.credentialsMissing': 'Agent 缺少凭据',
  'ai.credentialsRejected': 'Agent 认证失败',
  'ai.modelUnavailable': '模型不可用',
  'ai.sensitiveDiagnostic': 'Agent 敏感错误',
} as const

export function errorMessage(error: unknown, fallback?: (error: unknown) => string): string {
  if (
    error &&
    typeof error === 'object' &&
    'code' in error &&
    typeof error.code === 'string' &&
    Object.hasOwn(diagnostics, error.code)
  ) {
    return translate(
      normalizeLocale(document.documentElement.lang),
      diagnostics[error.code as keyof typeof diagnostics],
    )
  }
  if (fallback) return fallback(error)
  if (error instanceof Error) return error.message
  if (error && typeof error === 'object' && 'params' in error) {
    const params = (error as { params?: Record<string, string> }).params
    if (params?.message) return params.message
  }
  return typeof error === 'string' ? error : JSON.stringify(error)
}
