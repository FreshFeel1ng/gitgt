import { afterEach, expect, it, vi } from 'vitest'
import {
  markAiActivationPending,
  mascotHop,
  playAiActivation,
  playAiFrameSweep,
  playMascotPoke,
  playMascotTravel,
  mascotTravel,
  mascotBounds,
} from './motion'
import { nextLook, selectCast } from './MascotCharacter'

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  document.body.replaceChildren()
  delete document.documentElement.dataset.reduceMotion
  delete document.documentElement.dataset.aiFrameSweep
  delete document.documentElement.dataset.mascotPoke
})

it('keeps all regular and holiday characters available while favoring the holiday', () => {
  const ordinary = ['a', 'b', 'c', 'd']
  const festive = ['e', 'f', 'g']
  const choices = Array.from({ length: 36 }, (_, i) => selectCast(i, festive, ordinary))
  expect(choices.filter((choice) => choice.festive)).toHaveLength(24)
  expect(new Set(choices.map((choice) => choice.preset))).toEqual(
    new Set([...ordinary, ...festive]),
  )
  expect(selectCast(0, [], ordinary)).toEqual({ preset: 'a', festive: false })
})

it('changes the portrait even when a random step wraps a small holiday cast', () => {
  const ordinary = Array.from({ length: 71 }, (_, i) => i)
  for (const size of [0, 1, 2, 5, 12]) {
    const holiday = ordinary.slice(0, size)
    for (let look = 0; look < 96; look++) {
      const current = selectCast(look, holiday, ordinary)
      for (let step = 1; step <= 64; step++) {
        const next = selectCast(nextLook(look, step, holiday, ordinary), holiday, ordinary)
        expect(next.preset !== current.preset || next.festive !== current.festive).toBe(true)
      }
    }
  }
})

it('plays only one activation per enable, independently of a previous introduction', () => {
  vi.useFakeTimers()
  const entered = vi.fn()
  window.addEventListener('gitgt:ai-activated', entered)
  try {
    for (let i = 0; i < 2; i++) {
      markAiActivationPending(true)
      expect(playAiActivation()).toBe(true)
      expect(playAiActivation()).toBe(false)
      expect(document.documentElement.dataset.aiFrameSweep).toBe('true')
      vi.advanceTimersByTime(2900)
      expect(document.documentElement.dataset.aiFrameSweep).toBeUndefined()
    }
    expect(entered).toHaveBeenCalledTimes(2)
  } finally {
    window.removeEventListener('gitgt:ai-activated', entered)
  }
})

it.each([true, false])(
  'uses the moving footer position for both dialog directions (reverse %s)',
  async (reverse) => {
    vi.useFakeTimers()
    document.body.innerHTML =
      '<div data-ai-mascot-slot><button class="ai-mascot"></button></div><button class="ai-footer-entry"></button><div class="ai-bubble"><span class="ai-mascot"></span></div>'
    const footer = document.querySelector<HTMLElement>('.ai-mascot')!
    footer.getBoundingClientRect = () => new DOMRect(320, 500, 20, 20)
    document.querySelector('.ai-footer-entry')!.getBoundingClientRect = () =>
      new DOMRect(520, 466, 20, 20)
    document.querySelector('.ai-bubble .ai-mascot')!.getBoundingClientRect = () =>
      new DOMRect(180, 90, 20, 20)
    const done = vi.fn()
    let finish!: () => void
    const finished = new Promise<void>((resolve) => {
      finish = resolve
    })
    const original = HTMLElement.prototype.animate
    let path!: Keyframe[]
    HTMLElement.prototype.animate = (frames) => {
      path = frames as Keyframe[]
      return { finished, cancel: vi.fn() } as unknown as Animation
    }
    try {
      playMascotPoke(reverse, done)
      expect(document.querySelector<HTMLElement>('.ai-mascot-flight')!.style.left).toBe(
        reverse ? '190px' : '330px',
      )
      expect(path[0].transform).toContain('translate(-50%, -50%) translate(0px, 0px)')
      expect(path.at(-1)?.transform).toContain(
        reverse ? 'translate(140px, 410px)' : 'translate(200px, -34px)',
      )
      expect(done).not.toHaveBeenCalled()
      finish()
      await finished
      expect(done).toHaveBeenCalledTimes(1)
      expect(document.querySelector('.ai-mascot-flight')).toBeNull()
    } finally {
      if (original) HTMLElement.prototype.animate = original
      else Reflect.deleteProperty(HTMLElement.prototype, 'animate')
    }
  },
)

it.each([
  [0, 400],
  [320, 10],
  [20, 20],
])('keeps a steady horizontal pace and softens each landing from %i to %i', (from, to) => {
  let previousScale = 1
  for (const frame of mascotHop(from, to, false)) {
    const [x, y, , scaleX, scaleY = scaleX] = String(frame.transform)
      .match(/-?\d+(?:\.\d+)?(?:e-?\d+)?/g)!
      .map(Number)
    expect(x).toBeCloseTo(from + (to - from) * frame.offset!)
    expect(y).toBeGreaterThanOrEqual(-25)
    expect(y).toBeLessThanOrEqual(0)
    expect(Math.abs(scaleY - previousScale)).toBeLessThan(0.1)
    previousScale = scaleY
  }
  expect(previousScale).toBe(1)
})

it('uses the same landing position for walking and reverse exit and skips flights under reduced motion', () => {
  const frames = mascotHop(100, 40, false)
  expect(frames.at(-1)?.transform).toContain('translate(40px, 0px)')
  expect(mascotHop(100, 40, true).at(-1)).toEqual(frames.at(-1))
  document.documentElement.dataset.reduceMotion = 'true'
  const done = vi.fn()
  playMascotPoke(true, done)
  expect(done).toHaveBeenCalledTimes(1)
})

it('cancels the activation sweep when AI is switched off mid-animation', () => {
  vi.useFakeTimers()
  markAiActivationPending(true)
  playAiActivation()
  vi.advanceTimersByTime(600)
  markAiActivationPending(false)
  expect(document.documentElement.dataset.aiFrameSweep).toBeUndefined()
  expect(vi.getTimerCount()).toBe(0)
  expect(playAiActivation()).toBe(false)
})

it.each([false, true])(
  'keeps only the latest sweep when a long press interrupts activation %s',
  (activate) => {
    vi.useFakeTimers()
    markAiActivationPending(activate)
    expect(activate ? playAiActivation() : playAiFrameSweep()).toBe(true)
    vi.advanceTimersByTime(1100)
    expect(playAiFrameSweep()).toBe(true)
    expect(vi.getTimerCount()).toBe(1)
    vi.advanceTimersByTime(1800)
    expect(document.documentElement.dataset.aiFrameSweep).toBe('true')
    vi.advanceTimersByTime(1100)
    expect(document.documentElement.dataset.aiFrameSweep).toBeUndefined()
    expect(vi.getTimerCount()).toBe(0)
  },
)

it.each(['system', 'app'])(
  'skips both sweep triggers with reduced motion from the %s',
  (source) => {
    vi.useFakeTimers()
    vi.stubGlobal('matchMedia', () => ({ matches: source === 'system' }))
    try {
      document.documentElement.dataset.reduceMotion = String(source === 'app')
      markAiActivationPending(true)
      expect(playAiActivation()).toBe(false)
      expect(playAiFrameSweep()).toBe(false)
      expect(document.documentElement.dataset.aiFrameSweep).toBeUndefined()
      expect(vi.getTimerCount()).toBe(0)
    } finally {
      vi.unstubAllGlobals()
    }
  },
)

it('ignores a late flight completion after an explicit toggle or project switch', async () => {
  document.body.innerHTML =
    '<div data-ai-mascot-slot><button class="ai-mascot"></button></div><button class="ai-footer-entry"></button>'
  const done = vi.fn()
  const cancel = vi.fn()
  const original = HTMLElement.prototype.animate
  HTMLElement.prototype.animate = () =>
    ({ finished: Promise.resolve(), cancel }) as unknown as Animation
  try {
    playMascotPoke(false, done)?.()
    await Promise.resolve()
    expect(cancel).toHaveBeenCalledOnce()
    expect(done).not.toHaveBeenCalled()
    playMascotPoke(false, done)
    document.querySelector('.ai-footer-entry')!.remove()
    await Promise.resolve()
    expect(done).not.toHaveBeenCalled()
    expect(document.querySelector('.ai-mascot-flight')).toBeNull()
  } finally {
    if (original) HTMLElement.prototype.animate = original
    else Reflect.deleteProperty(HTMLElement.prototype, 'animate')
  }
})

it('joins interrupted movement and reverses the exit without snapping to a stored target', async () => {
  const slot = document.createElement('span')
  document.body.append(slot)
  const cancel = vi.fn()
  const frames: Keyframe[][] = []
  const finishes: (() => void)[] = []
  slot.animate = (values) => {
    frames.push(values as Keyframe[])
    return {
      cancel,
      finished: new Promise<void>((resolve) => finishes.push(resolve)),
    } as unknown as Animation
  }
  slot.style.transform = 'translateX(42px)'
  playMascotTravel(slot, 0, 42, 'walk')
  expect(frames[0][0].transform).toContain('translate(0px, 0px)')
  const current = 'matrix(1, 0, 0, 1, 23, -8)'
  vi.spyOn(window, 'getComputedStyle').mockReturnValue({
    transform: current,
    opacity: '0.8',
  } as CSSStyleDeclaration)
  for (const mode of ['replay', 'leave', 'return', 'walk'] as const) {
    playMascotTravel(slot, 90, 23, mode)
    const keys = frames.at(-1)!
    expect(keys[0]).toMatchObject({ transform: current, opacity: 0.8, offset: 0 })
    expect(keys[1].offset).toBeGreaterThanOrEqual(0.09)
    expect(keys.at(-1)?.offset).toBe(1)
    expect(keys.every((item, index) => !index || item.offset! > keys[index - 1].offset!)).toBe(true)
  }
  expect(frames[2].at(-1)?.opacity).toBe(0)
  expect(frames[3].at(-1)?.transform).toBe(slot.style.transform)
  expect(cancel).toHaveBeenCalledTimes(4)
  finishes[0]()
  await Promise.resolve()
  expect(mascotTravel(slot)).toBeTruthy()
  document.documentElement.dataset.reduceMotion = 'true'
  expect(playMascotTravel(slot, 23, 0, 'leave')).toBeUndefined()
  expect(cancel).toHaveBeenCalledTimes(5)
  expect(mascotTravel(slot)).toBeUndefined()
})

it('keeps the path inside the free footer width when an install control appears', () => {
  document.body.innerHTML =
    '<footer class="statusbar"><span data-ai-mascot-slot></span><button data-install-update hidden></button><span class="statusbar-right"></span></footer>'
  const slot = document.querySelector<HTMLElement>('[data-ai-mascot-slot]')!
  const install = document.querySelector<HTMLElement>('[data-install-update]')!
  Object.defineProperties(slot, { offsetLeft: { value: 90 }, offsetWidth: { value: 32 } })
  install.getBoundingClientRect = () => new DOMRect(320, 0, 100, 28)
  document.querySelector('.statusbar-right')!.getBoundingClientRect = () =>
    new DOMRect(740, 0, 120, 28)
  expect(mascotBounds(slot).room).toBe(606)
  install.hidden = false
  expect(mascotBounds(slot)).toEqual({ left: 90, room: 186, center: 186 })
})
