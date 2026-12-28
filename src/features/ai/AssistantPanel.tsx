import { isCompositionKey } from '../../shared/keyboard'
import { useLayoutEffect, useRef, useState } from 'react'
import { t } from '../git/i18n'
import { errorText } from '../git/lib/ipc'
import { copyText } from '../git/lib/clipboard'
import { errorMessage } from './api'
import { executeAssistant, type AssistantNavigation } from './assistant'
import { describe, label, type Step } from './assistant-plan'

type Approval = { title: string; details: string; confirm: () => void; summary?: () => void }
export default function AssistantPanel({
  root,
  navigation,
}: {
  root: string
  navigation: AssistantNavigation
}) {
  const [input, setInput] = useState('')
  const [request, setRequest] = useState('')
  const [steps, setSteps] = useState<Step[]>([])
  const [index, setIndex] = useState(-1)
  const [results, setResults] = useState<Record<number, string>>({})
  const [approval, setApproval] = useState<Approval>()
  const [error, setError] = useState('')
  const [running, setRunning] = useState(false)
  const task = useRef<AbortController | null>(null)
  const scroll = useRef<HTMLDivElement>(null)
  useLayoutEffect(
    () => () => {
      task.current?.abort()
      task.current = null
    },
    [root],
  )
  useLayoutEffect(() => {
    if (scroll.current) scroll.current.scrollTop = scroll.current.scrollHeight
  }, [approval, results, error])
  const submit = async () => {
    if (!input.trim() || task.current) return
    const controller = (task.current = new AbortController())
    const { signal } = controller
    setRunning(true)
    setSteps([])
    setResults({})
    setError('')
    setIndex(-1)
    setRequest(input)
    setInput('')
    try {
      await executeAssistant(root, input, navigation, signal, {
        plan: setSteps,
        start: setIndex,
        result: (i, text) => {
          if (task.current === controller) setResults((old) => ({ ...old, [i]: text }))
        },
        approve: (title, details, allowSummary) =>
          new Promise<void | 'summary'>((resolve, reject) => {
            signal.throwIfAborted()
            const stop = () => reject(signal.reason)
            signal.addEventListener('abort', stop, { once: true })
            const finish = (choice?: 'summary') => {
              signal.removeEventListener('abort', stop)
              setApproval(undefined)
              resolve(choice)
            }
            setApproval({
              title,
              details,
              confirm: () => finish(),
              summary: allowSummary ? () => finish('summary') : undefined,
            })
          }),
      })
    } catch (reason) {
      if (task.current === controller)
        setError(
          signal.aborted ? t('git.commandHistory.cancelled') : errorMessage(reason, errorText),
        )
    } finally {
      if (task.current === controller) {
        task.current = null
        setRunning(false)
        setApproval(undefined)
      }
    }
  }
  return (
    <>
      <div className="ai-conversation ai-plan" ref={scroll}>
        {request && <div className="ai-message ai-user">{request}</div>}
        {steps.length > 0 && <strong>{label('操作计划')}</strong>}
        {steps.map((step, i) => (
          <div key={i} className="ai-message">
            <strong>
              {i + 1}. {describe(step)}
            </strong>
            {results[i] && <div>{results[i]}</div>}
            {results[i] && step.action === 'draft' && (
              <button
                className="button secondary"
                onClick={() => void copyText(results[i], label('生成提交说明'))}
              >
                {label('复制')}
              </button>
            )}
          </div>
        ))}
        {running && !approval && (
          <div role="status" className="ai-accent">
            {t('git.commandHistory.running')} ·{' '}
            {steps.length ? index + 1 + '/' + steps.length : label('操作计划')}
          </div>
        )}
        {approval && (
          <div className="ai-decision">
            <strong>{approval.title}</strong>
            <div className="ai-message">{approval.details}</div>
          </div>
        )}
        {error && (
          <div role="alert" className="text-danger ai-message">
            {error}
          </div>
        )}
      </div>
      <div className="ai-composer">
        {!running && (
          <textarea
            aria-label={label('操作助手输入')}
            placeholder={label('操作助手输入')}
            maxLength={4096}
            value={input}
            onChange={(event) => setInput(event.target.value)}
            onKeyDown={(event) => {
              if (
                event.key === 'Enter' &&
                !event.shiftKey &&
                !isCompositionKey(event.nativeEvent)
              ) {
                event.preventDefault()
                void submit()
              }
            }}
          />
        )}
        <div className="ai-row">
          {running ? (
            <button className="button secondary" onClick={() => task.current?.abort()}>
              {label('取消')}
            </button>
          ) : (
            <button
              className="button primary"
              disabled={!input.trim()}
              onClick={() => void submit()}
            >
              {label('发送消息')}
            </button>
          )}
          {approval?.summary && (
            <button className="button secondary" onClick={approval.summary}>
              {label('仅分析摘要')}
            </button>
          )}
          {approval && (
            <button className="button primary" onClick={approval.confirm}>
              {approval.summary ? label('继续完整分析') : label('确认执行')}
            </button>
          )}
        </div>
      </div>
    </>
  )
}
