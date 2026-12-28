import { createLayoutObserver } from '../../shared/layout-observer'
import {
  Component,
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from 'react'
import { translate } from '../../i18n'
import type { Locale } from '../../shared/locale'
import type { Gesture } from './mascot-speech'
import {
  mascotBounds,
  mascotTravel,
  motionReduced,
  playMascotTravel,
  stopMascotTravel,
} from './motion'

const doubleClickDelay = 320
const Character = lazy(() => import('./MascotCharacter'))
const fallback = (
  <span className="ai-mascot-fallback" aria-hidden="true">
    ✦
  </span>
)

class MascotBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false }
  static getDerivedStateFromError() {
    return { failed: true }
  }
  render() {
    return this.state.failed ? fallback : this.props.children
  }
}

export type AiMascotState =
  | 'idle'
  | 'click'
  | 'refresh'
  | 'thinking'
  | 'success'
  | 'error'
  | 'working'
  | 'sending'
  | 'celebrate'

const expression = {
  idle: 'idle',
  click: 'happy',
  refresh: 'working',
  thinking: 'thinking',
  success: 'happy',
  error: 'confused',
  working: 'working',
  sending: 'sending',
  celebrate: 'celebrate',
} as const

export function useMotionReduced() {
  const [reduced, setReduced] = useState(motionReduced)
  useEffect(() => {
    const sync = () => setReduced(motionReduced())
    const query = window.matchMedia?.('(prefers-reduced-motion: reduce)')
    query?.addEventListener?.('change', sync)
    const observer = new MutationObserver(sync)
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-reduce-motion'],
    })
    return () => {
      query?.removeEventListener?.('change', sync)
      observer.disconnect()
    }
  }, [])
  return reduced
}

export function AiMascot({
  state = 'idle',
  locale,
  onActivate,
  onDoubleClick,
  onLongPress,
  caption,
  gesture,
  clickId,
  projectRoot,
  activeMotion = false,
  foreground = false,
  reduced = false,
  interactive = true,
  compact = false,
}: {
  state?: AiMascotState
  locale: string
  onActivate?: () => void
  onDoubleClick?: () => void
  onLongPress?: () => void
  caption?: string
  gesture?: Gesture
  clickId?: number
  projectRoot?: string | null
  activeMotion?: boolean
  foreground?: boolean
  reduced?: boolean
  interactive?: boolean
  compact?: boolean
}) {
  const [look, setLook] = useState(() => Math.floor(Math.random() * 96))
  const [ready, setReady] = useState(false)
  const anchor = useRef<HTMLSpanElement>(null)
  const position = useRef(0)
  const figure = useRef<HTMLSpanElement>(null)
  const press = useRef<number | undefined>(undefined)
  const click = useRef<number | undefined>(undefined)
  const held = useRef(false)
  const introduced = useRef(false)
  const swapping = useRef<Animation | undefined>(undefined)
  const lastSwap = useRef(-Infinity)
  const previousState = useRef(state)
  const previousClick = useRef(clickId)
  const label = translate(locale as Locale, '小美')
  const nextLook = useRef((value: number, step: number) => value + step)
  const arrived = useCallback((next?: typeof nextLook.current) => {
    if (next) nextLook.current = next
    setReady(true)
  }, [])
  const animated = foreground && !reduced && ready
  const react = useCallback(
    (click: boolean) => {
      const node = figure.current
      if (!animated || !node?.animate) return
      const start = swapping.current ? getComputedStyle(node).transform : 'scale(1)'
      swapping.current?.cancel()
      const action = node.animate(
        [
          { transform: start, easing: 'ease-out' },
          {
            transform: click ? 'scale(1.05, 0.9)' : 'scale(0.9, 1.08)',
            offset: 0.16,
            easing: click ? 'ease-out' : 'ease-in-out',
          },
          {
            transform: click ? 'translateY(-7px) scale(0.96, 1.06)' : 'scale(1.08, 0.95)',
            offset: 0.5,
            easing: click ? 'ease-in' : 'ease-in-out',
          },
          {
            transform: click ? 'scale(1.05, 0.93)' : 'scale(0.98, 1.02)',
            offset: 0.8,
            easing: 'ease-out',
          },
          { transform: 'scale(1)' },
        ],
        { duration: click ? 420 : 360 },
      )
      swapping.current = action
      void action.finished?.then(
        () => {
          if (swapping.current === action) swapping.current = undefined
        },
        () => {},
      )
    },
    [animated],
  )
  const vary = useCallback(() => {
    lastSwap.current = performance.now()
    const step = 1 + Math.floor(Math.random() * 64)
    const choose = nextLook.current
    setLook((value) => choose(value, step))
    react(false)
  }, [react])
  useEffect(() => {
    const slot = anchor.current?.closest<HTMLElement>('[data-ai-mascot-slot]')
    if (!activeMotion || !slot) return
    let bar: Element | null = null
    const bounds = () => mascotBounds(slot)
    const alignCaption = (left: number) => {
      const remaining = window.innerWidth - left - position.current
      slot.style.setProperty('--mascot-caption-offset', `${Math.min(0, remaining - 190)}px`)
    }
    const place = (x: number, left: number) => {
      position.current = x
      alignCaption(left)
      slot.style.transform = `translateX(${x}px)`
    }
    const enter = () => {
      if (!animated || slot.hasAttribute('data-exiting')) return
      const { center, left } = bounds()
      playMascotTravel(slot, center, 0, introduced.current ? 'replay' : 'enter')
      place(0, left)
      introduced.current = true
      schedule()
    }
    if (reduced) introduced.current = true
    window.addEventListener('gitgt:ai-activated', enter)
    const resize = () => {
      const { left, room } = bounds()
      if (slot.hasAttribute('data-exiting')) return
      if (position.current > room) {
        stopMascotTravel(slot)
        place(room, left)
      } else alignCaption(left)
    }
    const observer = typeof ResizeObserver === 'undefined' ? null : createLayoutObserver(resize)
    const observeBar = () => {
      const current = slot.closest('.statusbar')
      if (bar !== current) {
        observer?.disconnect()
        bar = current
        if (bar) {
          observer?.observe(bar)
          for (const node of bar.querySelectorAll(
            '.statusbar-right, #save-status, [data-install-update]',
          ))
            observer?.observe(node)
        }
      }
      resize()
    }
    window.addEventListener('gitgt:rendered', observeBar)
    observeBar()
    let timer: number
    const schedule = () => {
      window.clearTimeout(timer)
      timer = window.setTimeout(
        () => {
          if (
            !slot.matches(':hover') &&
            !mascotTravel(slot) &&
            !slot.querySelector(':focus-visible') &&
            !slot.hasAttribute('data-exiting')
          ) {
            const { room, left } = bounds()
            if (room >= 32) {
              const target = Math.random() * room
              const to =
                Math.abs(target - position.current) >= 24
                  ? target
                  : position.current > room / 2
                    ? 0
                    : room
              playMascotTravel(slot, position.current, to, 'walk')
              place(to, left)
            }
          }
          schedule()
        },
        7000 + Math.random() * 6000,
      )
    }
    if (!introduced.current) enter()
    else if (animated) schedule()
    return () => {
      window.removeEventListener('gitgt:ai-activated', enter)
      window.removeEventListener('gitgt:rendered', observeBar)
      observer?.disconnect()
      window.clearTimeout(timer)
      if (!slot.hasAttribute('data-exiting')) stopMascotTravel(slot)
    }
  }, [activeMotion, animated, reduced])
  useEffect(() => {
    if (!activeMotion || !animated) return
    const timer = window.setInterval(vary, 30000)
    return () => {
      window.clearInterval(timer)
      swapping.current?.cancel()
      swapping.current = undefined
    }
  }, [activeMotion, animated, vary])
  useEffect(() => {
    const changed = previousState.current !== state
    previousState.current = state
    if (
      activeMotion &&
      changed &&
      state !== 'idle' &&
      state !== 'click' &&
      animated &&
      performance.now() - lastSwap.current >= 360
    )
      vary()
  }, [activeMotion, state, animated, vary])
  useEffect(() => {
    if (animated) return
    const slot = anchor.current?.closest<HTMLElement>('[data-ai-mascot-slot]')
    if (slot?.hasAttribute('data-exiting')) mascotTravel(slot)?.finish?.()
    swapping.current?.cancel()
    if (!foreground) {
      window.clearTimeout(press.current)
      window.clearTimeout(click.current)
    }
  }, [animated, foreground])
  const resume = useCallback(() => {
    window.clearTimeout(press.current)
    const slot = anchor.current?.closest<HTMLElement>('[data-ai-mascot-slot]')
    const animation = slot && mascotTravel(slot)
    if (animation?.playState === 'paused') animation.play()
  }, [])
  useEffect(
    () => () => {
      window.clearTimeout(click.current)
      held.current = false
      resume()
    },
    [projectRoot, resume],
  )
  useEffect(() => {
    if (clickId && clickId !== previousClick.current) react(true)
    previousClick.current = clickId
  }, [clickId, react])
  const content = (
    <span
      className="ai-mascot-travel"
      data-gesture={animated ? gesture : undefined}
      aria-hidden="true"
    >
      <span ref={figure} className="ai-mascot-look">
        <MascotBoundary>
          <Suspense fallback={fallback}>
            <Character
              look={look}
              state={expression[state]}
              compact={compact}
              paused={reduced || !foreground}
              arrived={arrived}
            />
          </Suspense>
        </MascotBoundary>
      </span>
    </span>
  )
  return (
    <span ref={anchor} className={`ai-mascot-wrap ${compact ? 'ai-mascot-wrap--compact' : ''}`}>
      {caption && (
        <span className="ai-mascot-caption" aria-hidden="true">
          {caption}
        </span>
      )}
      {interactive ? (
        <button
          type="button"
          className="ai-mascot"
          aria-label={label}
          data-tip={label}
          onPointerDown={(event) => {
            if (event.button !== 0 || !onLongPress) return
            if (event.detail > 1) window.clearTimeout(click.current)
            const slot = anchor.current?.closest<HTMLElement>('[data-ai-mascot-slot]')
            const animation = slot && mascotTravel(slot)
            if (animation?.playState === 'running') animation.pause()
            held.current = false
            window.clearTimeout(press.current)
            press.current = window.setTimeout(() => {
              held.current = true
              window.clearTimeout(click.current)
              onLongPress()
            }, 620)
          }}
          onPointerUp={() => {
            window.clearTimeout(press.current)
            // Keep a moving target still while the browser decides whether this was a double click.
            if (held.current) resume()
            else press.current = window.setTimeout(resume, doubleClickDelay + 20)
          }}
          onPointerCancel={resume}
          onPointerLeave={resume}
          onClick={(event) => {
            if (held.current && event.detail) return
            if (!event.detail) onActivate?.()
            else if (event.detail === 1)
              click.current = window.setTimeout(() => {
                if (!anchor.current?.closest('[data-exiting]')) onActivate?.()
              }, doubleClickDelay)
          }}
          onDoubleClick={() => {
            window.clearTimeout(click.current)
            resume()
            if (held.current || anchor.current?.closest('[data-exiting]')) return
            vary()
            onDoubleClick?.()
          }}
        >
          {content}
        </button>
      ) : (
        <span className="ai-mascot ai-mascot--static" aria-label={label}>
          {content}
        </span>
      )}
    </span>
  )
}
