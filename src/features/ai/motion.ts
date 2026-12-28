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
  // Only a replay needs a style flush to restart the running CSS animations.
  if (element.dataset.aiFrameSweep) {
    delete element.dataset.aiFrameSweep
    void element.offsetWidth
  }
  element.dataset.aiFrameSweep = 'true'
  clearTimeout(frameSweepTimer)
  frameSweepTimer = setTimeout(() => {
    delete element.dataset.aiFrameSweep
  }, 2900)
  return true
}

const hopSamples = 12

export function mascotHop(from: number, to: number, entrance: boolean) {
  const frames: Keyframe[] = []
  const direction = Math.sign(to - from)
  const heights = [25, 17, 7]
  const stops = [0, 0.39, 0.8, 1]
  const contact = [0, 0.1, 0.06, 0]
  // Sample once. Both sides of each landing share a pose while horizontal travel stays linear.
  for (const [index, height] of heights.entries()) {
    for (let step = 0; step < hopSamples; step++) {
      const time = step / hopSamples
      const progress = stops[index] + (stops[index + 1] - stops[index]) * time
      const arc = 4 * time * (1 - time)
      const lift = arc * arc * (2 - arc)
      const squash = (1 - lift) ** 3 * contact[time < 0.5 ? index : index + 1]
      const scale = 1 + lift * (height / 260)
      const angle = direction * (time - 0.5) * lift * height
      frames.push({
        offset: progress,
        transform: `translate(${from + (to - from) * progress}px, ${-height * lift}px) rotate(${angle}deg) scale(${scale + squash}, ${scale - squash})`,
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
  if (!slot.animate || motionReduced()) {
    stopMascotTravel(slot)
    return
  }
  const prior = travel.get(slot)
  const pose = getComputedStyle(slot)
  const start = {
    transform: pose.transform || 'none',
    opacity: Number(pose.opacity || 1),
    offset: 0,
  }
  stopMascotTravel(slot)
  const frames: Keyframe[] =
    mode === 'return'
      ? [start, { transform: slot.style.transform || 'none', opacity: 1, offset: 1 }]
      : mascotHop(from, to, mode === 'enter' || mode === 'leave')
  let duration = mode === 'walk' ? 1250 : 1550
  if (mode === 'leave') {
    frames.reverse()
    for (const frame of frames) frame.offset = 1 - frame.offset!
  }
  if (prior && (mode === 'walk' || mode === 'leave')) {
    // Blend the sampled pose into the first crest instead of snapping to ground in one frame.
    frames.splice(0, hopSamples / 2, { ...start, easing: 'ease-in-out' })
  } else if (mode === 'leave') {
    frames[0] = start
  } else if (mode === 'replay') {
    for (const frame of frames) frame.offset = 0.22 + frame.offset! * 0.78
    frames.unshift({ ...start, easing: 'ease-in-out' })
    duration = 1980
  } else if (mode === 'return') {
    duration = 360
  }
  const animation = slot.animate(frames, {
    duration,
    easing: mode === 'return' ? 'cubic-bezier(0.22, 0.7, 0.25, 1)' : 'linear',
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
  const path = Array.from({ length: 9 }, (_, index) => {
    const t = index / 8
    const arc = 4 * t * (1 - t)
    return {
      opacity: 1 - (t < 0.5 ? 0.3 : 0.75) * (1 - arc),
      transform: `translate(-50%, -50%) translate(${x * t}px, ${y * t - arc * 14}px) scale(${0.5 + 0.15 * t + arc * 0.725})`,
    }
  })
  const animation = flight.animate(path, {
    duration: 640,
    easing: 'cubic-bezier(0.36, 0, 0.72, 0.5)',
  })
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
