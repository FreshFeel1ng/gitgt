import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it, vi } from 'vitest'
import { MultiPicker } from './MultiPicker'
import { Picker } from './Picker'
import { filterPicker } from './SettingsControls'

it.each(['single', 'multiple'])(
  'keeps %s picker focus inside keyboard-opened menus and discards a disabled menu',
  async (kind) => {
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
    const host = document.createElement('div')
    document.body.append(host)
    const root = createRoot(host)
    const onPick = vi.fn()
    const options = ['first', 'second'].map((id) => ({ id, label: id }))
    const render = (searchable: boolean, disabled = false, inherited = false) => {
      const props = { label: 'Branch', options, searchable, disabled, onPick }
      return act(async () =>
        root.render(
          <fieldset disabled={inherited}>
            {kind === 'single' ? (
              <Picker {...props} value="second" />
            ) : (
              <MultiPicker
                {...props}
                value={['second']}
                maxSelected={1}
                emptyLabel="Select"
                emptyMenuLabel="Empty"
              />
            )}
          </fieldset>,
        ),
      )
    }
    try {
      for (const searchable of [false, true]) {
        await render(searchable)
        const trigger = host.querySelector('button')!
        trigger.focus()
        await act(async () => trigger.click())
        const menu = document.querySelector('[data-context-menu]')!
        const option = menu.querySelector<HTMLButtonElement>('button:not(:disabled)')!
        expect(document.activeElement).toBe(searchable ? menu.querySelector('input') : option)
        expect(option.textContent).toBe(kind === 'single' ? 'first' : 'second')
        await render(searchable, !searchable, searchable)
        expect(trigger.getAttribute('aria-expanded')).toBe('false')
        expect(menu.isConnected).toBe(false)
        await render(searchable)
        expect(document.querySelector('[data-context-menu]')).toBeNull()
        expect(onPick).not.toHaveBeenCalled()
      }
      await render(false)
      const trigger = host.querySelector('button')!
      await act(async () => trigger.click())
      const key = (key: string) =>
        act(async () => {
          document.activeElement!.dispatchEvent(
            new KeyboardEvent('keydown', { key, bubbles: true }),
          )
        })
      await key('Enter')
      expect(onPick).toHaveBeenCalledWith(kind === 'single' ? 'first' : [])
      if (kind === 'multiple') await key('Escape')
      expect(document.activeElement).toBe(trigger)
    } finally {
      await act(async () => root.unmount())
      host.remove()
      vi.unstubAllGlobals()
    }
  },
)

it('searches long branch lists and selects the matching complete name', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  const host = document.createElement('div')
  document.body.append(host)
  const root = createRoot(host),
    picked = vi.fn()
  const options = vi.fn(() =>
    Array.from({ length: 250 }, (_, i) => ({
      id: `branch-${i}`,
      label: `branch-${i}`,
    })),
  )
  try {
    await act(async () =>
      root.render(
        <Picker
          label="Branch"
          searchable
          value="branch-0"
          valueLabel="Current branch"
          options={options}
          onPick={picked}
        />,
      ),
    )
    expect(options).not.toHaveBeenCalled()
    expect(host.querySelector('button')?.textContent).toContain('Current branch')
    await act(async () => host.querySelector<HTMLButtonElement>('button')!.click())
    expect(options).toHaveBeenCalled()
    const input = document.querySelector<HTMLInputElement>('[data-context-menu] input')!
    expect(document.activeElement).toBe(input)
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(
        input,
        'branch-249',
      )
      input.dispatchEvent(new Event('input', { bubbles: true }))
    })
    const match = [
      ...document.querySelectorAll<HTMLButtonElement>('[data-context-menu] button'),
    ].find((button) => button.textContent?.includes('branch-249'))!
    expect(match).toBeTruthy()
    await act(async () => match.click())
    expect(picked).toHaveBeenCalledWith('branch-249')
    expect(document.querySelector('[data-context-menu]')).toBeNull()
  } finally {
    await act(async () => root.unmount())
    host.remove()
    vi.unstubAllGlobals()
  }
})

it('places the selected branch first without changing the order of other options', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  const host = document.createElement('div')
  document.body.append(host)
  const root = createRoot(host)
  try {
    await act(async () =>
      root.render(
        <Picker
          label="Branch"
          searchable
          selectedFirst
          value="feature/selected"
          options={[
            { id: 'feature/alpha', label: 'feature/alpha' },
            { id: 'feature/selected', label: 'feature/selected' },
            { id: 'feature/omega', label: 'feature/omega' },
          ]}
          onPick={() => {}}
        />,
      ),
    )
    await act(async () => host.querySelector<HTMLButtonElement>('button')!.click())
    const options = [...document.querySelectorAll<HTMLButtonElement>('[data-context-menu] button')]
    expect(options.map((option) => option.textContent)).toEqual([
      'feature/selected',
      'feature/alpha',
      'feature/omega',
    ])
    expect(options[0].getAttribute('aria-pressed')).toBe('true')
  } finally {
    await act(async () => root.unmount())
    host.remove()
    vi.unstubAllGlobals()
  }
})

it('keeps every selected filter value bounded while exposing its complete text', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  const host = document.createElement('div')
  document.body.append(host)
  const root = createRoot(host)
  const labels = Array.from(
    { length: 32 },
    (_, index) => `${'origin/'.repeat(index + 1)}${'功能分支-'.repeat(index + 1)}${index}`,
  )
  try {
    for (const label of labels) {
      await act(async () =>
        root.render(
          <Picker
            label="Branch"
            className={filterPicker}
            value={label}
            options={[{ id: label, label }]}
            onPick={() => {}}
          />,
        ),
      )
      const button = host.querySelector<HTMLButtonElement>('button')!
      expect(button.className).toContain('max-w-[240px]')
      expect(button.dataset.tip).toBe(label)
      expect(button.querySelector('.truncate')?.textContent).toBe(label)
    }
    const finalLabel = labels.at(-1)!
    await act(async () => host.querySelector<HTMLButtonElement>('button')!.click())
    const option = [
      ...document.querySelectorAll<HTMLButtonElement>('[data-context-menu] button'),
    ].find((button) => button.textContent === finalLabel)!
    expect(option).toBeTruthy()
    expect(option.title).toBe(finalLabel)
    expect(option.querySelector<HTMLElement>('.truncate')?.title).toBe(finalLabel)
    expect(option.querySelector('.whitespace-normal')).toBeNull()
    expect(
      Number.parseFloat((document.querySelector('[data-context-menu]') as HTMLElement).style.width),
    ).toBeLessThanOrEqual(240)
  } finally {
    await act(async () => root.unmount())
    host.remove()
    vi.unstubAllGlobals()
  }
})
