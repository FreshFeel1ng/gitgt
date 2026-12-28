let activationPending = false
let mascotTimer: ReturnType<typeof setTimeout> | undefined
let frameSweepTimer: ReturnType<typeof setTimeout> | undefined

export function motionReduced() {
  return (
    document.documentElement.dataset.reduceMotion === 'true' ||
    window.matchMedia?.('(prefers-reduced-motion: reduce)').matches === true
  )
}

export function markAiActivationPending(enabled: boolean) {
  activationPending = enabled
  if (!enabled) {
    clearTimeout(frameSweepTimer)
    delete document.documentElement.dataset.aiFrameSweep
  }
}

export function playAiActivation() {
  if (!activationPending) return false
  activationPending = false
  window.dispatchEvent(new Event('gitgt:ai-activated'))
  return playAiFrameSweep()
}

/** Play a one-shot sweep around the application's outer frame. */
export function playAiFrameSweep() {
  if (motionReduced()) return false
  const element = document.documentElement
  delete element.dataset.aiFrameSweep
  void element.offsetWidth
  element.dataset.aiFrameSweep = 'true'
  clearTimeout(frameSweepTimer)
  frameSweepTimer = setTimeout(() => {
    delete element.dataset.aiFrameSweep
  }, 2900)
  return true
}

export function mascotHop(from: number, to: number, entrance: boolean) {
  const frames: Keyframe[] = []
  const direction = Math.sign(to - from)
  const heights = [25, 17, 7]
  const stops = [0, 0.39, 0.8, 1]
  // Sample the arcs once. Web Animations interpolates transform and opacity on the compositor.
  for (const [index, height] of heights.entries()) {
    for (let step = 0; step < 8; step++) {
      const time = step / 8
      const progress = stops[index] + (stops[index + 1] - stops[index]) * time
      const arc = 4 * time * (1 - time)
      const squash = index === 0 ? 0 : (1 - arc) * (1 - time) * 0.16
      const scale = 1 + arc * (height / 140)
      const angle = direction * (time - 0.5) * arc * height
      frames.push({
        offset: progress,
        transform: `translate(${from + (to - from) * progress}px, ${-height * arc}px) rotate(${angle}deg) scale(${scale + squash}, ${scale - squash})`,
        opacity: entrance && index === 0 ? Math.min(1, time * 3) : 1,
      })
    }
  }
  frames.push({ transform: `translate(${to}px, 0px) rotate(0deg) scale(1)`, offset: 1 })
  return frames
}

export function mascotBounds(slot: HTMLElement) {
  const left = slot.offsetLeft + (slot.offsetParent?.getBoundingClientRect().left ?? 0)
  const obstacles = slot
    .closest('.statusbar')
    ?.querySelectorAll('.statusbar-right, [data-install-update]:not([hidden])')
  const right = Math.min(
    window.innerWidth,
    ...Array.from(obstacles ?? [], (node) => node.getBoundingClientRect().left),
  )
  const room = Math.max(0, right - left - slot.offsetWidth - 12)
  const center = Math.min(room, Math.max(0, window.innerWidth / 2 - left - slot.offsetWidth / 2))
  return { left, room, center }
}

// Both the React view and the shell use this slot. A replacement must sample
// the visible pose before canceling the preceding animation.
const travel = new WeakMap<HTMLElement, Animation>()
export function mascotTravel(slot: HTMLElement) {
  return travel.get(slot)
}

export function stopMascotTravel(slot: HTMLElement) {
  travel.get(slot)?.cancel()
  travel.delete(slot)
}

export function playMascotTravel(
  slot: HTMLElement,
  from: number,
  to: number,
  mode: 'enter' | 'replay' | 'walk' | 'leave' | 'return',
) {
  const prior = travel.get(slot)
  const pose = getComputedStyle(slot)
  const start = {
    transform: pose.transform || 'none',
    opacity: Number(pose.opacity || 1),
    offset: 0,
  }
  stopMascotTravel(slot)
  if (!slot.animate || motionReduced()) return
  const frames =
    mode === 'return'
      ? [start, { transform: slot.style.transform || 'none', opacity: 1, offset: 1 }]
      : mascotHop(from, to, mode === 'enter' || mode === 'leave')
  let duration = mode === 'walk' ? 1250 : 1550
  if (mode === 'leave') {
    frames.reverse()
    for (const frame of frames) frame.offset = 1 - frame.offset!
    frames[0] = start
  } else if (mode === 'replay') {
    for (const frame of frames) frame.offset = 0.22 + frame.offset! * 0.78
    frames.unshift(start)
    duration = 1980
  } else if (mode === 'return') {
    duration = 360
  } else if (prior && mode === 'walk') {
    frames[0] = start
  }
  const animation = slot.animate(frames, {
    duration,
    easing: 'linear',
    fill: mode === 'leave' ? 'forwards' : 'none',
  })
  travel.set(slot, animation)
  void animation.finished?.then(
    () => {
      if (travel.get(slot) === animation && mode !== 'leave') travel.delete(slot)
    },
    () => {},
  )
  return animation
}

export function playMascotPoke(reverse: boolean, done: () => void) {
  const footer = document.querySelector<HTMLElement>('[data-ai-mascot-slot] .ai-mascot')
  const other = document.querySelector<HTMLElement>(
    reverse ? '.ai-bubble .ai-mascot' : '.ai-footer-entry',
  )
  if (motionReduced() || !footer || !other || !footer.animate) {
    done()
    return
  }
  const from = (reverse ? other : footer).getBoundingClientRect()
  const to = (reverse ? footer : other).getBoundingClientRect()
  const flight = document.createElement('span')
  flight.className = 'ai-mascot-flight'
  flight.setAttribute('aria-hidden', 'true')
  flight.style.left = `${from.x + from.width / 2}px`
  flight.style.top = `${from.y + from.height / 2}px`
  document.body.append(flight)
  const x = to.x + to.width / 2 - from.x - from.width / 2
  const y = to.y + to.height / 2 - from.y - from.height / 2
  const animation = flight.animate(
    [
      { opacity: 0.7, transform: 'translate(0, 0) scale(0.5)' },
      {
        opacity: 1,
        transform: `translate(${x * 0.48}px, ${y * 0.48 - 14}px) scale(1.3)`,
        offset: 0.48,
      },
      { opacity: 0.25, transform: `translate(${x}px, ${y}px) scale(0.65)` },
    ],
    { duration: 640, easing: 'cubic-bezier(0.45, 0, 0.85, 0.55)' },
  )
  let cancelled = false
  void animation.finished.then(
    () => {
      flight.remove()
      if (
        cancelled ||
        !footer.isConnected ||
        !other.isConnected ||
        footer.closest('[data-exiting]')
      )
        return
      if (!reverse) {
        document.documentElement.dataset.mascotPoke = 'true'
        clearTimeout(mascotTimer)
        mascotTimer = setTimeout(() => delete document.documentElement.dataset.mascotPoke, 620)
      }
      done()
    },
    () => flight.remove(),
  )
  return () => {
    cancelled = true
    animation.cancel()
    flight.remove()
  }
}
