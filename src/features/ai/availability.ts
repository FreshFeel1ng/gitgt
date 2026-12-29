import type { AgentInfo } from './api'
import type { AiPreferences } from './preferences'

let agents: AgentInfo[] = []
const agentListeners = new Set<() => void>()
export const detectedAgents = () => agents
const modelListeners = new Set<() => void>()
let revision = 0
export const modelRevision = () => revision
export function invalidateModels() {
  revision++
  for (const listener of modelListeners) listener()
}
export function subscribeModels(listener: () => void) {
  modelListeners.add(listener)
  return () => {
    modelListeners.delete(listener)
  }
}
export function subscribeAgents(listener: () => void) {
  agentListeners.add(listener)
  return () => {
    agentListeners.delete(listener)
  }
}
export function publishAgents(result: AgentInfo[]) {
  agents = result
  for (const listener of agentListeners) listener()
  return result
}
function hasAgent(id: string, catalog: readonly AgentInfo[]) {
  return catalog.some((agent) => agent.id === id && agent.installed && agent.supported)
}
export function isAiAvailable(settings: AiPreferences, catalog: readonly AgentInfo[]) {
  return settings.enabled && hasAgent(settings.agent, catalog)
}
export function knownUnavailable(id: string) {
  return agents.length > 0 && !hasAgent(id, agents)
}
