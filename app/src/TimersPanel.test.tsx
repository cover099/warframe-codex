import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { WorldTimers } from './backend'
import { getWorldTimers } from './backend'
import type { BaroItem, BaroTrader } from './BaroStockPanel'
import TimersPanel from './TimersPanel'

vi.mock('./backend', () => ({
  getWorldTimers: vi.fn(),
  getArbitrations: vi.fn(() => Promise.resolve({ arbitrations: [] })),
}))

const DAY = 86400
/** 2026-12-07T00:00:00Z, a Monday: the weekly reset. */
const RESET = 1_796_601_600
/** Monday 2026-11-30, noon UTC: half a day into the reset week. */
const NOW = RESET - 7 * DAY + 12 * 3600
const WEEK_KEY = 'tennoscope.weekly.2970'

function world(overrides: Partial<WorldTimers> = {}): WorldTimers {
  return {
    cycles: [],
    baro: null,
    varzia: null,
    resets: [{ name: 'Archon hunt', detail: 'Archon Amar', ends: RESET }],
    fissures: [],
    ...overrides,
  }
}

function offer(item: string, overrides: Partial<BaroItem>): BaroItem {
  return { item, ducats: 0, credits: 100_000, owned: 0, mastered: false, masterable: false, platinum: null, plat_per_ducat: null, ...overrides }
}

const STOCK: BaroItem[] = [
  offer('Prisma Gorgon', { ducats: 600, credits: 250_000, masterable: true, mastered: true, platinum: 60, plat_per_ducat: 0.1 }),
  offer('Prisma Grakata', { ducats: 500, masterable: true, owned: 1, platinum: 80, plat_per_ducat: 0.16 }),
  offer('Primed Continuity', { ducats: 350, owned: 2, platinum: 35, plat_per_ducat: 0.1 }),
  offer('Noble Animal Glyph', { ducats: 50 }),
  offer('Prisma Shade', { masterable: true, platinum: 90 }),
]

function baro(overrides: Partial<BaroTrader> = {}): BaroTrader {
  return {
    name: "Baro Ki'Teer", location: 'Strata Relay (Earth)', arrives: NOW - DAY, leaves: NOW + DAY,
    inventory: STOCK, holdings_known: true, ...overrides,
  }
}

async function mount(timers: WorldTimers) {
  vi.mocked(getWorldTimers).mockResolvedValue(timers)
  const view = render(<TimersPanel />)
  await act(async () => { await vi.advanceTimersByTimeAsync(0) })
  return view
}

/** Advance the clock as the panel's one-second tick would see it. */
async function jumpTo(unix: number) {
  vi.setSystemTime(unix * 1000)
  await act(async () => { await vi.advanceTimersByTimeAsync(1000) })
}

const checkbox = (name: string) => screen.getByRole('checkbox', { name: new RegExp(`^${name}`) })
const weeklyTab = () => screen.getByRole('button', { name: /^Weekly/ })

beforeEach(() => {
  vi.useFakeTimers({ now: NOW * 1000 })
  localStorage.clear()
})
afterEach(() => {
  cleanup()
  vi.useRealTimers()
})

describe('weekly checklist', () => {
  it('ticks chores, counts Netracells and keeps the week across a remount', async () => {
    const first = await mount(world())
    fireEvent.click(weeklyTab())
    expect(weeklyTab()).toHaveTextContent('Weekly 0/15')
    expect(screen.getByText('Resets in 6d 12h')).toBeInTheDocument()
    expect(screen.getByText('Archon Amar')).toBeInTheDocument()
    expect(screen.queryByText("Baro Ki'Teer")).not.toBeInTheDocument()
    expect(checkbox('Nightwave weeklies')).toBeInTheDocument()
    expect(checkbox('Descendia \\(Steel Path\\)')).toBeInTheDocument()
    expect(checkbox('Descendia \\(Normal\\)')).toBeInTheDocument()
    expect(screen.queryByText('Optional')).not.toBeInTheDocument()
    // Extra weeklies and Kuva vendors start disabled until enabled in Customize.
    expect(screen.queryByText('Archimedean Yonta: 35k Kuva')).not.toBeInTheDocument()
    expect(screen.queryByText('Teshin: 10k Kuva ×25')).not.toBeInTheDocument()
    expect(screen.queryByText('Help Clem')).not.toBeInTheDocument()

    fireEvent.click(checkbox('Archon Hunt'))
    for (let run = 0; run < 4; run++) fireEvent.click(screen.getByRole('button', { name: 'Netracells: one more' }))
    expect(screen.getByLabelText('Netracells runs')).toHaveTextContent('4/5')
    expect(checkbox('Netracells')).not.toBeChecked()
    fireEvent.click(screen.getByRole('button', { name: 'Netracells: one more' }))
    expect(checkbox('Netracells')).toBeChecked()
    expect(screen.getByRole('button', { name: 'Netracells: one more' })).toBeDisabled()
    expect(weeklyTab()).toHaveTextContent('Weekly 2/15')
    expect(JSON.parse(localStorage.getItem(WEEK_KEY) ?? '{}')).toEqual({ archon: 1, netracells: 5 })

    first.unmount()
    await mount(world())
    expect(weeklyTab()).toHaveTextContent('Weekly 2/15')
    fireEvent.click(weeklyTab())
    expect(checkbox('Archon Hunt')).toBeChecked()
    expect(checkbox('Netracells')).toBeChecked()

    fireEvent.click(checkbox('Archon Hunt'))
    expect(checkbox('Archon Hunt')).not.toBeChecked()
    expect(JSON.parse(localStorage.getItem(WEEK_KEY) ?? '{}')).toEqual({ netracells: 5 })
  })

  it('reduces and clamps the Netracells cap when Deep or Temporal Archimedea are ticked', async () => {
    await mount(world())
    fireEvent.click(weeklyTab())
    expect(screen.getByLabelText('Netracells runs')).toHaveTextContent('0/5')

    // Fill all 5 Netracells, then tick Deep Archimedea: cap drops to 3 and runs clamp to 3/3.
    fireEvent.click(checkbox('Netracells'))
    expect(screen.getByLabelText('Netracells runs')).toHaveTextContent('5/5')

    fireEvent.click(checkbox('Deep Archimedea'))
    expect(screen.getByLabelText('Netracells runs')).toHaveTextContent('3/3')
    expect(checkbox('Netracells')).toBeChecked()

    // Tick Temporal Archimedea too: cap drops to 1 and runs clamp to 1/1.
    fireEvent.click(checkbox('Temporal Archimedea'))
    expect(screen.getByLabelText('Netracells runs')).toHaveTextContent('1/1')
    expect(checkbox('Netracells')).toBeChecked()
    expect(JSON.parse(localStorage.getItem(WEEK_KEY) ?? '{}')).toEqual({
      'deep-archimedea': 1,
      'temporal-archimedea': 1,
      netracells: 1,
    })

    // Unticking one Archimedea restores 2 pulses (1/3, no longer complete).
    fireEvent.click(checkbox('Temporal Archimedea'))
    expect(screen.getByLabelText('Netracells runs')).toHaveTextContent('1/3')
    expect(checkbox('Netracells')).not.toBeChecked()
  })

  it('unchecks everything when the weekly reset passes, even before the next fetch', async () => {
    await mount(world())
    fireEvent.click(weeklyTab())
    fireEvent.click(checkbox('Archon Hunt'))
    fireEvent.click(checkbox('Kahl'))
    expect(weeklyTab()).toHaveTextContent('Weekly 2/15')

    await jumpTo(RESET - 60)
    expect(checkbox('Archon Hunt')).toBeChecked()

    // The fetched timers still say the old reset; the list rolls over on the clock anyway.
    await jumpTo(RESET + 5)
    expect(checkbox('Archon Hunt')).not.toBeChecked()
    expect(checkbox('Kahl')).not.toBeChecked()
    expect(weeklyTab()).toHaveTextContent('Weekly 0/15')
    expect(screen.getByText('Resets in 6d 23h')).toBeInTheDocument()

    // A tick in the new week replaces the old week's record.
    fireEvent.click(checkbox('Duviri Circuit'))
    expect(localStorage.getItem(WEEK_KEY)).toBeNull()
    expect(JSON.parse(localStorage.getItem('tennoscope.weekly.2971') ?? '{}')).toEqual({ 'duviri-circuit': 1 })
  })

  it('ignores a stored earlier week and resets all on demand', async () => {
    localStorage.setItem('tennoscope.weekly.2969', JSON.stringify({ archon: 1, kahl: 1 }))
    await mount(world())
    fireEvent.click(weeklyTab())
    expect(checkbox('Archon Hunt')).not.toBeChecked()

    const reset = screen.getByRole('button', { name: 'Reset all' })
    expect(reset).toBeDisabled()
    fireEvent.click(checkbox('Archon Hunt'))
    fireEvent.click(checkbox('Bird 3'))
    expect(reset).toBeEnabled()
    fireEvent.click(reset)
    expect(screen.getAllByRole('checkbox').filter(box => (box as HTMLInputElement).checked)).toHaveLength(0)
    expect(localStorage.getItem(WEEK_KEY)).toBeNull()
    expect(localStorage.getItem('tennoscope.weekly.2969')).toBeNull()
  })

  it('falls back to next Monday before the timers load, and lists Baro while he visits', async () => {
    vi.mocked(getWorldTimers).mockReturnValue(new Promise(() => {}))
    render(<TimersPanel />)
    fireEvent.click(weeklyTab())
    expect(screen.getByText('Resets in 6d 12h')).toBeInTheDocument()
    cleanup()

    await mount(world({ baro: baro() }))
    fireEvent.click(weeklyTab())
    expect(weeklyTab()).toHaveTextContent('Weekly 0/16')
    expect(checkbox("Baro Ki'Teer")).toBeInTheDocument()
  })
})

describe('weekly checklist synced from the inventory', () => {
  const auto = (done: Record<string, number>, notes: Record<string, string> = {}) =>
    world({ weekly_auto: { synced_unix: NOW - 3600, done, notes } })
  const row = (name: string) => checkbox(name).closest('li') as HTMLElement
  const stored = () => JSON.parse(localStorage.getItem(WEEK_KEY) ?? 'null') as unknown

  it('ticks what the sync proves, with live notes, and shrinks the Netracells cap', async () => {
    await mount(auto(
      { archon: 1, 'deep-archimedea': 1, netracells: 2, 'duviri-circuit': 1 },
      { nightwave: '2/7 acts', 'duviri-circuit': 'SP 10/10' },
    ))
    expect(weeklyTab()).toHaveTextContent('Weekly 3/15')
    fireEvent.click(weeklyTab())

    expect(checkbox('Archon Hunt')).toBeChecked()
    expect(within(row('Archon Hunt')).getByText('Synced')).toBeInTheDocument()
    expect(checkbox('Deep Archimedea')).toBeChecked()
    expect(screen.getByLabelText('Netracells runs')).toHaveTextContent('2/3')
    expect(within(row('Netracells')).getByText('Synced')).toBeInTheDocument()
    expect(checkbox('Duviri Circuit')).toBeChecked()
    expect(within(row('Duviri Circuit')).getByText('SP 10/10')).toBeInTheDocument()
    expect(checkbox('Nightwave weeklies')).not.toBeChecked()
    expect(within(row('Nightwave weeklies')).getByText('2/7 acts')).toBeInTheDocument()
    expect(within(row('Nightwave weeklies')).queryByText('Synced')).not.toBeInTheDocument()
    // Nothing manual yet: nothing stored, nothing to reset.
    expect(stored()).toBeNull()
    expect(screen.getByRole('button', { name: 'Reset all' })).toBeDisabled()

    // Ticking Temporal Archimedea by hand spends 2 more pulses: Netracells clamps to 1/1.
    fireEvent.click(checkbox('Temporal Archimedea'))
    expect(screen.getByLabelText('Netracells runs')).toHaveTextContent('1/1')
    expect(checkbox('Netracells')).toBeChecked()
    expect(stored()).toEqual({ 'temporal-archimedea': 1, netracells: 1 })
  })

  it('keeps a manual untick over a synced tick across refetches, until re-ticked', async () => {
    const view = await mount(auto({ archon: 1 }))
    fireEvent.click(weeklyTab())
    fireEvent.click(checkbox('Archon Hunt'))
    expect(checkbox('Archon Hunt')).not.toBeChecked()
    expect(within(row('Archon Hunt')).queryByText('Synced')).not.toBeInTheDocument()
    expect(stored()).toEqual({ archon: 0 })

    // A new inventory sync refetches; the untick holds and the new sync's ticks arrive.
    vi.mocked(getWorldTimers).mockResolvedValue(auto({ archon: 1, kahl: 1 }))
    view.rerender(<TimersPanel syncedAt={NOW} />)
    await act(async () => { await vi.advanceTimersByTimeAsync(0) })
    expect(checkbox('Archon Hunt')).not.toBeChecked()
    expect(checkbox("Kahl's Garrison")).toBeChecked()
    expect(weeklyTab()).toHaveTextContent('Weekly 1/15')

    view.unmount()
    await mount(auto({ archon: 1 }))
    fireEvent.click(weeklyTab())
    expect(checkbox('Archon Hunt')).not.toBeChecked()

    // Ticking it again agrees with the sync, so no override is left behind.
    fireEvent.click(checkbox('Archon Hunt'))
    expect(checkbox('Archon Hunt')).toBeChecked()
    expect(stored()).toBeNull()
  })

  it('reset all drops the manual overrides and falls back to the sync', async () => {
    await mount(auto({ archon: 1, netracells: 3 }))
    fireEvent.click(weeklyTab())
    fireEvent.click(checkbox('Archon Hunt'))
    fireEvent.click(checkbox("Kahl's Garrison"))
    fireEvent.click(screen.getByRole('button', { name: 'Netracells: one more' }))
    expect(stored()).toEqual({ archon: 0, kahl: 1, netracells: 4 })

    const reset = screen.getByRole('button', { name: 'Reset all' })
    fireEvent.click(reset)
    expect(checkbox('Archon Hunt')).toBeChecked()
    expect(checkbox("Kahl's Garrison")).not.toBeChecked()
    expect(screen.getByLabelText('Netracells runs')).toHaveTextContent('3/5')
    expect(stored()).toBeNull()
    expect(reset).toBeDisabled()
  })

  it('reads a week stored before auto-sync existed as manual ticks', async () => {
    localStorage.setItem(WEEK_KEY, JSON.stringify({ kahl: 1, netracells: 5, bogus: 'x' }))
    await mount(auto({ 'deep-archimedea': 1 }))
    fireEvent.click(weeklyTab())
    expect(checkbox("Kahl's Garrison")).toBeChecked()
    expect(screen.getByLabelText('Netracells runs')).toHaveTextContent('3/3')
  })
})

describe('Baro stock', () => {
  const names = () => within(screen.getByRole('list', { name: 'Stock' }))
    .queryAllByRole('listitem')
    .flatMap(row => row.querySelector('.baro-main b')?.textContent ?? [])

  async function openStock(trader = baro()) {
    await mount(world({ baro: trader }))
    fireEvent.click(screen.getByRole('button', { name: /5 items · View stock/ }))
  }

  it('shows cost, mastery, ownership and plat per ducat, best ratio first', async () => {
    await openStock()
    expect(names()).toEqual(['Prisma Grakata', 'Primed Continuity', 'Prisma Gorgon', 'Noble Animal Glyph', 'Prisma Shade'])
    const gorgon = screen.getByText('Prisma Gorgon').closest('li') as HTMLElement
    expect(gorgon).toHaveTextContent('600 ducats · 250K cr')
    expect(within(gorgon).getByText('Mastered')).toBeInTheDocument()
    expect(within(gorgon).getByText('60p')).toBeInTheDocument()
    expect(within(gorgon).getByText('10.0 p/100d')).toBeInTheDocument()
    const grakata = screen.getByText('Prisma Grakata').closest('li') as HTMLElement
    expect(within(grakata).getByText('Unmastered')).toBeInTheDocument()
    expect(within(grakata).getByText('Owned ×1')).toBeInTheDocument()
    expect(within(grakata).getByText('16.0 p/100d')).toBeInTheDocument()
    const continuity = screen.getByText('Primed Continuity').closest('li') as HTMLElement
    expect(within(continuity).queryByText(/Mastered|Unmastered/)).not.toBeInTheDocument()
    expect(within(continuity).getByText('Owned ×2')).toBeInTheDocument()
    expect(screen.getByText('Noble Animal Glyph').closest('li')).toHaveTextContent('—')

    fireEvent.click(screen.getByRole('button', { name: 'Close' }))
    expect(screen.queryByRole('list', { name: 'Stock' })).not.toBeInTheDocument()
    expect(screen.getByText('Resets')).toBeInTheDocument()
  })

  it('filters, searches and sorts', async () => {
    await openStock()
    fireEvent.click(screen.getByRole('button', { name: 'Unmastered' }))
    expect(names()).toEqual(['Prisma Grakata', 'Prisma Shade'])
    fireEvent.click(screen.getByRole('button', { name: 'Unowned' }))
    expect(names()).toEqual(['Prisma Gorgon', 'Noble Animal Glyph', 'Prisma Shade'])
    fireEvent.click(screen.getByRole('button', { name: 'All' }))

    const sort = screen.getByRole('combobox', { name: 'Sort by' })
    fireEvent.change(sort, { target: { value: 'unmastered' } })
    expect(names()).toEqual(['Prisma Grakata', 'Prisma Shade', 'Primed Continuity', 'Prisma Gorgon', 'Noble Animal Glyph'])
    fireEvent.change(sort, { target: { value: 'ducats' } })
    expect(names()).toEqual(['Prisma Gorgon', 'Prisma Grakata', 'Primed Continuity', 'Noble Animal Glyph', 'Prisma Shade'])
    fireEvent.change(sort, { target: { value: 'name' } })
    expect(names()).toEqual(['Noble Animal Glyph', 'Primed Continuity', 'Prisma Gorgon', 'Prisma Grakata', 'Prisma Shade'])

    fireEvent.change(screen.getByRole('searchbox', { name: 'Search stock' }), { target: { value: 'PRISMA' } })
    expect(names()).toEqual(['Prisma Gorgon', 'Prisma Grakata', 'Prisma Shade'])
    fireEvent.change(screen.getByRole('searchbox', { name: 'Search stock' }), { target: { value: 'nothing' } })
    expect(names()).toEqual([])
    expect(screen.getByText('Nothing matches.')).toBeInTheDocument()
  })

  it('claims no ownership before an inventory sync', async () => {
    await openStock(baro({ holdings_known: false }))
    expect(screen.getByRole('button', { name: 'Unowned' })).toBeDisabled()
    expect(screen.queryByText(/Owned ×/)).not.toBeInTheDocument()
    expect(screen.getAllByText('Unmastered')).not.toHaveLength(0)
  })

  it('offers no stock while Baro is away or has none listed', async () => {
    await mount(world({ baro: baro({ arrives: NOW + DAY, leaves: NOW + 3 * DAY }) }))
    expect(screen.getByText('Arrives in 1d 0h')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /View stock/ })).not.toBeInTheDocument()
    cleanup()

    await mount(world({ baro: baro({ inventory: [] }) }))
    expect(screen.getByText(/Here until 1d 0h/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /View stock/ })).not.toBeInTheDocument()
  })

  it('closes the stock view when Baro leaves', async () => {
    await openStock()
    expect(screen.getByRole('list', { name: 'Stock' })).toBeInTheDocument()
    await jumpTo(NOW + DAY + 1)
    expect(screen.queryByRole('list', { name: 'Stock' })).not.toBeInTheDocument()
  })
})

describe('nightwave acts viewer', () => {
  const ACTS = [
    { id: 'nw-elite-1', title: 'Antiquarian', desc: 'Open 4 relics', standing: 7000, daily: false, elite: true, ends: RESET },
    { id: 'nw-weekly-1', title: 'Jailer', desc: 'Complete 3 Capture missions', standing: 4500, daily: false, elite: false, ends: RESET },
    { id: 'nw-daily-1', title: 'Thrill Rider', desc: 'Kill 20 enemies on K-Drive', standing: 1000, daily: true, elite: false, ends: NOW + DAY },
  ]

  it('lists live acts, ticks them individually, and syncs weekly progress to Nightwave weeklies', async () => {
    const first = await mount(world({ nightwave_acts: ACTS }))
    fireEvent.click(weeklyTab())

    expect(screen.getByText('Antiquarian')).toBeInTheDocument()
    expect(screen.getByText('Open 4 relics')).toBeInTheDocument()
    expect(screen.getByText('0/2 weekly & elite done')).toBeInTheDocument()
    expect(checkbox('Nightwave weeklies')).not.toBeChecked()

    fireEvent.click(checkbox('Antiquarian'))
    expect(screen.getByText('1/2 weekly & elite done')).toBeInTheDocument()
    expect(screen.getByText('1/2 acts')).toBeInTheDocument()
    expect(checkbox('Nightwave weeklies')).not.toBeChecked()

    fireEvent.click(checkbox('Jailer'))
    expect(screen.getByText('2/2 weekly & elite done')).toBeInTheDocument()
    expect(checkbox('Nightwave weeklies')).toBeChecked()

    // Persists across remount and clears on Reset all.
    first.unmount()
    await mount(world({ nightwave_acts: ACTS }))
    fireEvent.click(weeklyTab())
    expect(checkbox('Antiquarian')).toBeChecked()
    expect(checkbox('Nightwave weeklies')).toBeChecked()

    fireEvent.click(screen.getByRole('button', { name: 'Reset all' }))
    expect(checkbox('Antiquarian')).not.toBeChecked()
    expect(checkbox('Nightwave weeklies')).not.toBeChecked()
  })
})

describe('weekly checklist customization', () => {
  it('enables extra weeklies and disables default ones, persists across remount, and restores defaults', async () => {
    const first = await mount(world())
    fireEvent.click(weeklyTab())
    expect(weeklyTab()).toHaveTextContent('Weekly 0/15')

    fireEvent.click(screen.getByRole('button', { name: 'Customize' }))
    const panel = screen.getByRole('region', { name: 'Customize weekly checklist' })

    // Extra Kuva vendor starts unchecked; turning it on adds it to the checklist.
    const yontaToggle = within(panel).getByRole('checkbox', { name: /^Archimedean Yonta: 35k Kuva/ })
    expect(yontaToggle).not.toBeChecked()
    fireEvent.click(yontaToggle)
    expect(weeklyTab()).toHaveTextContent('Weekly 0/16')

    // Disable a default chore (Kahl's Garrison) and Descendia (Normal).
    fireEvent.click(within(panel).getByRole('checkbox', { name: /^Kahl's Garrison/ }))
    fireEvent.click(within(panel).getByRole('checkbox', { name: /^Descendia \(Normal\)/ }))
    expect(weeklyTab()).toHaveTextContent('Weekly 0/14')

    fireEvent.click(screen.getByRole('button', { name: 'Done customizing' }))
    expect(checkbox('Archimedean Yonta: 35k Kuva')).toBeInTheDocument()
    expect(screen.queryByText("Kahl's Garrison")).not.toBeInTheDocument()
    expect(screen.queryByText('Descendia (Normal)')).not.toBeInTheDocument()

    // Persists across remount.
    first.unmount()
    await mount(world())
    expect(weeklyTab()).toHaveTextContent('Weekly 0/14')
    fireEvent.click(weeklyTab())
    expect(checkbox('Archimedean Yonta: 35k Kuva')).toBeInTheDocument()

    // Restore defaults brings the original 15 back and hides the extra again.
    fireEvent.click(screen.getByRole('button', { name: 'Customize' }))
    fireEvent.click(screen.getByRole('button', { name: 'Restore defaults' }))
    fireEvent.click(screen.getByRole('button', { name: 'Done customizing' }))
    expect(weeklyTab()).toHaveTextContent('Weekly 0/15')
    expect(screen.queryByText('Archimedean Yonta: 35k Kuva')).not.toBeInTheDocument()
    expect(checkbox("Kahl's Garrison")).toBeInTheDocument()
  })
})
