import { translate, type Key } from '../../i18n'
import type { Preferences } from '../../lib/settings'
import { h } from '../../views/controls'
import type { AgentInfo, AgentModel } from './api'
import { discoverModels, modelSelection } from './models'
import {
  AI_TASKS,
  taskRoute,
  type AiTaskKind,
  type AiPreferences,
  type AiRoute,
} from './preferences'

const labels: Record<AiTaskKind, Key> = {
  chat: '普通对话',
  commitDraft: '生成提交说明',
  summary: 'AI 总结',
  check: 'AI 检查',
  risk: '提交前风险检查',
  conflict: 'AI 处理',
  compare: 'AI 分支对比',
  error: 'AI 修复错误',
  action: 'AI 创建 Actions',
  assistant: 'AI 操作助手',
}
let expanded = false
export function renderTaskModels(t: (key: Key) => string, chevron: string) {
  return `<details class="ai-settings-detail" data-task-models ${expanded ? 'open' : ''}>
 <summary>${chevron}${h(t('任务模型配置'))}</summary>
 ${AI_TASKS.map((task) => {
   const label = t(labels[task])
   const select = (field: string, key: Key) =>
     `<select disabled data-route="${field}" aria-label="${h(label + ' · ' + t(key))}"></select>`
   return `<div class="ai-task-settings" data-ai-task="${task}"><span>${h(label)}</span>
 ${select('agent', '选择 Agent')}${select('model', '模型')}${select('effort', '推理强度')}
 <button type="button" class="text-button" aria-label="${h(label + ' · ' + t('确认恢复'))}">${h(t('确认恢复'))}</button></div>`
 }).join('')}
 <button type="button" class="button secondary" data-reset-tasks>${h(t('全部恢复默认'))}</button></details>`
}

export function bindTaskModels(
  panel: HTMLElement,
  { ai, locale }: Preferences,
  save: (next: Partial<AiPreferences>) => Promise<boolean>,
  fill: (
    settings: AiPreferences,
    catalog: AgentModel[],
    model: HTMLSelectElement,
    effort: HTMLSelectElement,
    locale: Preferences['locale'],
  ) => void,
) {
  const details = panel.querySelector<HTMLDetailsElement>('[data-task-models]')!
  const inherit = translate(locale, '继承全局')
  const resetAll = details.querySelector<HTMLButtonElement>('[data-reset-tasks]')!
  resetAll.disabled = !AI_TASKS.some((key) => ai.taskRoutes[key])
  resetAll.onclick = () => {
    const routes = { ...ai.taskRoutes }
    for (const key of AI_TASKS) delete routes[key]
    void save({ taskRoutes: routes })
  }
  let installed: AgentInfo[] = []
  let generation = 0
  const rows = AI_TASKS.map((task) => {
    const row = details.querySelector<HTMLElement>('[data-ai-task="' + task + '"]')!
    const [agent, model, effort] = Array.from(row.querySelectorAll('select'))
    const reset = row.querySelector('button')!
    const override = ai.taskRoutes[task] ?? {}
    const route = taskRoute(ai, task)
    const update = (next: Partial<AiRoute>) => {
      const routes = { ...ai.taskRoutes }
      if (Object.keys(next).length) routes[task] = next
      else delete routes[task]
      void save({ taskRoutes: routes })
    }
    reset.disabled = !ai.taskRoutes[task]
    reset.onclick = () => update({})
    agent.onchange = () => update(agent.value ? { agent: agent.value } : {})
    model.onchange = () =>
      update(model.value ? { agent: route.agent, ...modelSelection(model.value) } : {})
    effort.onchange = () => {
      const next = { ...override }
      if (effort.value === '@inherit') delete next.effort
      else next.effort = effort.value
      update(next)
    }
    return (version: number) => {
      const available = installed.some((item) => item.id === route.agent)
      agent.replaceChildren(
        new Option(inherit, ''),
        ...installed.map((item) => new Option(item.name, item.id)),
      )
      if (!available && override.agent) {
        const unavailable = new Option(override.agent, override.agent)
        unavailable.disabled = true
        agent.add(unavailable)
      }
      agent.value = override.agent ?? ''
      agent.disabled = !installed.length
      const settings = { ...ai, ...route }
      const render = (catalog: AgentModel[]) => {
        fill(settings, catalog, model, effort, locale)
        if (!override.agent) {
          model.prepend(new Option(inherit, ''))
          if (override.model === undefined) {
            model.value = ''
            effort.prepend(new Option(inherit, '@inherit'))
            if (override.effort === undefined) effort.value = '@inherit'
          }
        }
        model.disabled = effort.disabled = !available
      }
      render([])
      if (available)
        void discoverModels(settings)
          .then((catalog) => {
            if (details.isConnected && version === generation && details.open) render(catalog)
          })
          .catch(() => {})
    }
  })
  const render = () => {
    const version = ++generation
    if (details.open) for (const draw of rows) draw(version)
  }
  details.ontoggle = () => {
    if (!details.isConnected) return
    expanded = details.open
    render()
  }
  return (agents: AgentInfo[]) => {
    installed = agents.filter((item) => item.supported && item.installed)
    render()
  }
}
