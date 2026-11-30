import { cleanup, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const clipboard = vi.hoisted(() => ({ writeText: vi.fn((_text: string) => Promise.resolve()) }))
vi.mock('@tauri-apps/plugin-clipboard-manager', () => clipboard)
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.reject(new Error('no backend in tests'))) }))

import PrimeSetsPanel, { type PrimeSetEntry, type PrimeSetPart, type PrimeSetsView } from './PrimeSetsPanel'

function part(name: string, needed: number, held: number, platinum: number | null): PrimeSetPart {
  return { name, market_name: name, needed, held, missing: Math.max(0, needed - held), platinum }
}

function entry(overrides: Partial<PrimeSetEntry> & Pick<PrimeSetEntry, 'name'>): PrimeSetEntry {
  return {
    path: `/Lotus/${overrides.name.replace(/ /g, '')}`,
    market_set_name: `${overrides.name} Set`,
    image_name: null,
    tab: 'warframe',
    owned: false,
    mastered: false,
    vaulted: false,
    status: 'complete',
    complete_sets: 1,
    missing_parts: 0,
    held_parts: 4,
    set_platinum: null,
    parts_platinum: 0,
    parts_priced: true,
    set_bonus: null,
    missing_cost: null,
    parts: [],
    ...overrides,
  }
}

const wisp = entry({
  name: 'Wisp Prime', vaulted: true, mastered: true, owned: true,
  set_platinum: 65, parts_platinum: 53, set_bonus: 12,
  parts: [part('Blueprint', 1, 1, 20), part('Chassis', 1, 1, 8), part('Neuroptics', 1, 1, 15), part('Systems', 1, 1, 10)],
})
const ash = entry({
  name: 'Ash Prime', complete_sets: 2, set_platinum: 90, parts_platinum: 94, set_bonus: -4,
  parts: [part('Blueprint', 1, 2, 30), part('Chassis', 1, 2, 20), part('Neuroptics', 1, 3, 24), part('Systems', 1, 2, 20)],
})
const kamas = entry({
  name: 'Dual Kamas Prime', tab: 'melee', status: 'one_part_away', complete_sets: 0, missing_parts: 1, held_parts: 4,
  set_platinum: 40, parts_platinum: 24, set_bonus: 16, missing_cost: 5,
  parts: [part('Blueprint', 1, 1, 6), part('Blade', 2, 1, 5), part('Handle', 2, 2, 4)],
})
const braton = entry({
  name: 'Braton Prime', tab: 'primary', status: 'partial', complete_sets: 0, missing_parts: 3, held_parts: 1, mastered: true,
  set_platinum: 15, parts_platinum: 12, set_bonus: 3, missing_cost: 9,
  parts: [part('Blueprint', 1, 1, 3), part('Barrel', 1, 0, 3), part('Receiver', 1, 0, 3), part('Stock', 1, 0, 3)],
})

const view: PrimeSetsView = {
  catalog_ready: true,
  holdings_known: true,
  prices_ready: true,
  summary: { complete_sets: 3, complete_platinum: 245, mastered_complete_sets: 1, mastered_complete_platinum: 65, one_part_away: 1 },
  sets: [ash, wisp, kamas, braton],
}

const load = () => Promise.resolve(view)

function shownNames() {
  return within(screen.getByRole('list', { name: 'Prime sets' }))
    .getAllByRole('listitem')
    .map(item => item.getAttribute('aria-label'))
}

beforeEach(() => clipboard.writeText.mockClear())
afterEach(cleanup)

function withSets(sets: PrimeSetEntry[]) {
  return () => Promise.resolve({ ...view, sets })
}

describe('PrimeSetsPanel trade chat and pricing', () => {
  it('prices a WTS line from the parts when the set has no price, and leaves it bare with neither', async () => {
    const user = userEvent.setup()
    render(<PrimeSetsPanel loadSets={withSets([
      { ...wisp, set_platinum: null, set_bonus: null },
      { ...ash, set_platinum: null, set_bonus: null, parts_priced: false },
    ])}/>)
    await user.click(await screen.findByRole('button', { name: 'Copy WTS for Wisp Prime' }))
    expect(clipboard.writeText).toHaveBeenLastCalledWith('WTS [Wisp Prime] Set 53p')
    await user.click(screen.getByRole('button', { name: 'Copy WTS for Ash Prime' }))
    expect(clipboard.writeText).toHaveBeenLastCalledWith('WTS [Ash Prime] Set x2')
  })

  it('labels a set that sells for exactly its parts, and no bonus when a part is unpriced', async () => {
    render(<PrimeSetsPanel loadSets={withSets([
      { ...wisp, set_bonus: 0 },
      { ...ash, parts_priced: false },
    ])}/>)
    const wispCard = await screen.findByRole('listitem', { name: 'Wisp Prime' })
    expect(within(wispCard).getByText('Same as parts')).toBeInTheDocument()
    const ashCard = screen.getByRole('listitem', { name: 'Ash Prime' })
    // A comparison against parts with missing prices would be misleading.
    expect(within(ashCard).queryByText(/vs parts|set bonus/)).not.toBeInTheDocument()
    expect(within(ashCard).getByText('≥94p')).toBeInTheDocument()
  })

  it('counts each filter, honouring Mastered only', async () => {
    const user = userEvent.setup()
    render(<PrimeSetsPanel loadSets={load}/>)
    await screen.findByRole('list', { name: 'Prime sets' })
    const filters = screen.getByRole('group', { name: 'Show' })
    expect(within(filters).getAllByRole('button').map(button => button.textContent)).toEqual(['Ready to sell2', '1 part away1', 'All held4'])
    await user.click(screen.getByRole('button', { name: 'Mastered only' }))
    expect(within(filters).getAllByRole('button').map(button => button.textContent)).toEqual(['Ready to sell1', '1 part away0', 'All held2'])
    await user.click(within(filters).getByRole('button', { name: /^All held/ }))
    expect(shownNames()).toEqual(['Wisp Prime', 'Braton Prime'])
  })
})

describe('PrimeSetsPanel', () => {
  it('shows the summary strip', async () => {
    render(<PrimeSetsPanel loadSets={load}/>)
    const summary = await screen.findByLabelText('Prime set summary')
    expect(within(summary).getByText('Complete sets').nextElementSibling).toHaveTextContent('3245p')
    expect(within(summary).getByText('Mastered & complete').nextElementSibling).toHaveTextContent('165p')
    expect(within(summary).getByText('1 part away').nextElementSibling).toHaveTextContent('1')
  })

  it('opens on the sets ready to sell and switches to one part away and all held', async () => {
    const user = userEvent.setup()
    render(<PrimeSetsPanel loadSets={load}/>)
    await screen.findByRole('list', { name: 'Prime sets' })
    expect(shownNames()).toEqual(['Ash Prime', 'Wisp Prime'])

    await user.click(screen.getByRole('button', { name: /^1 part away/ }))
    expect(shownNames()).toEqual(['Dual Kamas Prime'])

    await user.click(screen.getByRole('button', { name: /^All held/ }))
    expect(shownNames()).toEqual(['Ash Prime', 'Wisp Prime', 'Dual Kamas Prime', 'Braton Prime'])
  })

  it('narrows to mastered items so selling costs no mastery', async () => {
    const user = userEvent.setup()
    render(<PrimeSetsPanel loadSets={load}/>)
    await screen.findByRole('list', { name: 'Prime sets' })
    await user.click(screen.getByRole('button', { name: 'Mastered only' }))
    expect(screen.getByRole('button', { name: 'Mastered only' })).toHaveAttribute('aria-pressed', 'true')
    expect(shownNames()).toEqual(['Wisp Prime'])

    await user.click(screen.getByRole('button', { name: /^1 part away/ }))
    expect(screen.queryByRole('list', { name: 'Prime sets' })).not.toBeInTheDocument()
    expect(screen.getByText('No set of a mastered item is one part away.')).toBeInTheDocument()
  })

  it('searches by name', async () => {
    const user = userEvent.setup()
    render(<PrimeSetsPanel loadSets={load}/>)
    await screen.findByRole('list', { name: 'Prime sets' })
    await user.type(screen.getByRole('searchbox', { name: 'Search Prime sets' }), 'wisp')
    expect(shownNames()).toEqual(['Wisp Prime'])
  })

  it('shows badges and the set bonus against the parts', async () => {
    render(<PrimeSetsPanel loadSets={load}/>)
    const wispCard = await screen.findByRole('listitem', { name: 'Wisp Prime' })
    expect(within(wispCard).getByText('Vaulted')).toBeInTheDocument()
    expect(within(wispCard).getByText('Mastered')).toBeInTheDocument()
    expect(within(wispCard).getByText('Owned')).toBeInTheDocument()
    expect(within(wispCard).getByText('×1 set')).toBeInTheDocument()
    expect(within(wispCard).getByText('+12p set bonus')).toHaveClass('up')

    const ashCard = screen.getByRole('listitem', { name: 'Ash Prime' })
    expect(within(ashCard).getByText('×2 sets')).toBeInTheDocument()
    expect(within(ashCard).getByText('-4p vs parts')).toHaveClass('down')
  })

  it('copies a single WTS line and confirms it', async () => {
    const user = userEvent.setup()
    render(<PrimeSetsPanel loadSets={load}/>)
    await user.click(await screen.findByRole('button', { name: 'Copy WTS for Wisp Prime' }))
    expect(clipboard.writeText).toHaveBeenCalledWith('WTS [Wisp Prime] Set 65p')
    expect(within(screen.getByRole('listitem', { name: 'Wisp Prime' })).getByText('Copied!')).toBeInTheDocument()
  })

  it('falls back to the browser clipboard when the Tauri one fails', async () => {
    const user = userEvent.setup()
    const browser = vi.fn((_text: string) => Promise.resolve())
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: browser } })
    clipboard.writeText.mockImplementationOnce(() => Promise.reject(new Error('not in Tauri')))
    render(<PrimeSetsPanel loadSets={load}/>)
    await user.click(await screen.findByRole('button', { name: 'Copy WTS for Ash Prime' }))
    await waitFor(() => expect(browser).toHaveBeenCalledWith('WTS [Ash Prime] Set x2 90p'))
  })

  it('builds one bulk WTS line from the ticked complete sets', async () => {
    const user = userEvent.setup()
    render(<PrimeSetsPanel loadSets={load}/>)
    const bulk = await screen.findByRole('region', { name: 'Bulk WTS' })
    expect(within(bulk).getByRole('button', { name: 'Copy WTS (0 sets)' })).toBeDisabled()

    await user.click(screen.getByRole('checkbox', { name: 'Select Wisp Prime for bulk WTS' }))
    await user.click(screen.getByRole('checkbox', { name: 'Select Ash Prime for bulk WTS' }))
    // The line follows the list's order, not the order the boxes were ticked.
    expect(within(bulk).getByText('WTS [Ash Prime] Set x2 90p | [Wisp Prime] Set 65p')).toBeInTheDocument()

    await user.click(within(bulk).getByRole('button', { name: 'Copy WTS (2 sets)' }))
    expect(clipboard.writeText).toHaveBeenCalledWith('WTS [Ash Prime] Set x2 90p | [Wisp Prime] Set 65p')
    expect(within(bulk).getByRole('button', { name: 'Copied!' })).toBeInTheDocument()
  })

  it('selects every complete set shown at once', async () => {
    const user = userEvent.setup()
    render(<PrimeSetsPanel loadSets={load}/>)
    const bulk = await screen.findByRole('region', { name: 'Bulk WTS' })
    await user.click(within(bulk).getByRole('checkbox', { name: 'Select all shown complete sets' }))
    expect(within(bulk).getByRole('button', { name: 'Copy WTS (2 sets)' })).toBeEnabled()
    await user.click(within(bulk).getByRole('button', { name: 'Clear' }))
    expect(within(bulk).getByRole('button', { name: 'Copy WTS (0 sets)' })).toBeDisabled()
  })

  it('offers no WTS for a set that is not complete, but prices what it is missing', async () => {
    const user = userEvent.setup()
    render(<PrimeSetsPanel loadSets={load}/>)
    await user.click(await screen.findByRole('button', { name: /^1 part away/ }))
    const card = screen.getByRole('listitem', { name: 'Dual Kamas Prime' })
    expect(within(card).queryByRole('button', { name: /Copy WTS/ })).not.toBeInTheDocument()
    expect(within(card).queryByRole('checkbox')).not.toBeInTheDocument()

    await user.click(within(card).getByRole('button', { name: /Dual Kamas Prime/ }))
    expect(within(card).getByText('Buy missing: ~5p', { exact: false })).toBeInTheDocument()
    const blade = within(card).getByRole('rowheader', { name: /Blade/ }).closest('tr')
    expect(blade).toHaveClass('missing')
    expect(blade).toHaveTextContent('1/2')
  })

  it('hands the set to the market and the Foundry when asked', async () => {
    const user = userEvent.setup()
    const onSellSet = vi.fn()
    const onOpenFoundry = vi.fn()
    render(<PrimeSetsPanel loadSets={load} onSellSet={onSellSet} onOpenFoundry={onOpenFoundry}/>)
    const card = await screen.findByRole('listitem', { name: 'Wisp Prime' })
    await user.click(within(card).getByRole('button', { name: 'Sell on market' }))
    expect(onSellSet).toHaveBeenCalledWith('Wisp Prime Set', 65)
    await user.click(within(card).getByRole('button', { name: 'Foundry' }))
    expect(onOpenFoundry).toHaveBeenCalledWith('/Lotus/WispPrime', 'Wisp Prime')
  })

  it('hides the market button without a handler', async () => {
    render(<PrimeSetsPanel loadSets={load}/>)
    const card = await screen.findByRole('listitem', { name: 'Wisp Prime' })
    expect(within(card).queryByRole('button', { name: 'Sell on market' })).not.toBeInTheDocument()
  })

  it('asks for a sync before an inventory has been read', async () => {
    render(<PrimeSetsPanel loadSets={() => Promise.resolve({ ...view, holdings_known: false, sets: [] })}/>)
    expect(await screen.findByText('Sync your inventory to see which Prime sets you hold.')).toBeInTheDocument()
  })

  it('reports a failed load', async () => {
    render(<PrimeSetsPanel loadSets={() => Promise.reject(new Error('boom'))}/>)
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not load Prime sets: Error: boom')
  })
})
