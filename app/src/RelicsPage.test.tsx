import { cleanup, render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { getRelics, type RelicsView } from './backend'
import RelicsPage, { type PlannedRelic, type PlannedRelicReward, type PlannedRelicsView } from './RelicsPage'

vi.mock('./backend', () => ({ getRelics: vi.fn() }))
afterEach(cleanup)

type Chances = [number, number, number, number]
const COMMON: Chances = [25.33, 23.33, 20, 16.67]
const UNCOMMON: Chances = [11, 13, 17, 20]
const RARE: Chances = [2, 4, 6, 10]

function reward(name: string, chances: Chances, need: Partial<PlannedRelicReward> = {}): PlannedRelicReward {
  return {
    name, chances, rarity: chances === COMMON ? 'common' : chances === UNCOMMON ? 'uncommon' : 'rare',
    platinum: 10, ducats: 45, needed_for: null, needed_missing: null, mastery_state: null, ...need,
  }
}
const needed = (parent: string, missing = 1) => ({ needed_for: parent, needed_missing: missing, mastery_state: 'needed' as const })

function relic(name: string, overrides: Partial<PlannedRelic>): PlannedRelic {
  const rewards = overrides.rewards ?? []
  const needed_chance = [0, 1, 2, 3].map(tier => rewards
    .filter(item => item.needed_for)
    .reduce((sum, item) => sum + item.chances[tier], 0)) as Chances
  return {
    name, era: name.split(' ')[0], vaulted: false, image_name: null, held: [1, 0, 0, 0],
    platinum_per_run: [5, 6, 7, 8], ducats_per_run: [30, 30, 30, 30], refine_gain: 3, radshare: 12, unpriced: 0,
    needed_parts: rewards.filter(item => item.needed_for).map(item => item.name),
    needed_chance, needed_held_chance: needed_chance[0], needed_best_chance: needed_chance[3],
    ...overrides, rewards,
  }
}

// Axi W1: two needed parts (Wisp Systems uncommon, Wisp Chassis rare), held at Flawless.
const wisp = relic('Axi W1', {
  held: [0, 0, 2, 0],
  rewards: [
    reward('Forma Blueprint', COMMON),
    reward('Bronco Prime Barrel', COMMON, { mastery_state: 'mastered' }),
    reward('Wisp Prime Systems Blueprint', UNCOMMON, needed('Wisp Prime')),
    reward('Wisp Prime Chassis Blueprint', RARE, needed('Wisp Prime')),
  ],
  needed_held_chance: 17 + 6,
  platinum_per_run: [10, 11, 12, 13],
})
// Lith G1: one needed common, held intact: the best odds of all.
const guandao = relic('Lith G1', {
  rewards: [reward('Guandao Prime Blade', COMMON, needed('Guandao Prime', 2)), reward('Forma Blueprint', COMMON)],
  platinum_per_run: [4, 4, 4, 4],
})
// Neo N1 and Meso M1 share their odds; Meso's radiant run is worth more, so it ranks first.
const neo = relic('Neo N1', { rewards: [reward('Nova Prime Chassis Blueprint', RARE, needed('Nova Prime'))], platinum_per_run: [1, 1, 1, 9] })
const meso = relic('Meso M1', { rewards: [reward('Mesa Prime Systems Blueprint', RARE, needed('Mesa Prime'))], platinum_per_run: [1, 1, 1, 20] })
// Requiem R1: nothing needed.
const plain = relic('Requiem R1', { rewards: [reward('Ash Prime Systems Blueprint', COMMON, { mastery_state: 'owned' })], platinum_per_run: [50, 50, 50, 50] })

function view(relics: PlannedRelic[]): PlannedRelicsView {
  return { table_ready: true, prices_ready: true, prices_date: '2026-11-29', mastery: 'live', relics }
}

beforeEach(() => {
  vi.mocked(getRelics).mockResolvedValue(view([wisp, guandao, neo, meso, plain]) as unknown as RelicsView)
})

const rowNames = () => within(screen.getByRole('list', { name: 'Relics' }))
  .getAllByRole('button', { expanded: false })
  .map(row => row.querySelector('b')?.textContent)

describe('relic planner', () => {
  it('filters to relics that drop an unmastered part, counting them on the toggle', async () => {
    const user = userEvent.setup()
    render(<RelicsPage/>)
    const toggle = await screen.findByRole('button', { name: /Drops unmastered/ })
    expect(toggle).toHaveTextContent('Drops unmastered 4')
    expect(toggle).toHaveAttribute('aria-pressed', 'false')
    expect(rowNames()).toHaveLength(5)

    await user.click(toggle)
    expect(toggle).toHaveAttribute('aria-pressed', 'true')
    expect(rowNames()).not.toContain('Requiem R1')
    expect(rowNames()).toHaveLength(4)
    expect(screen.getByText(/4 of 5 relics/)).toBeInTheDocument()

    // The count follows the other filters: of the Axi relics, one drops a needed part.
    await user.click(within(screen.getByRole('group', { name: 'Era' })).getByRole('button', { name: 'Axi' }))
    expect(toggle).toHaveTextContent('Drops unmastered 1')
    expect(rowNames()).toEqual(['Axi W1'])
  })

  it('says so when nothing left drops a needed part', async () => {
    const user = userEvent.setup()
    vi.mocked(getRelics).mockResolvedValue(view([plain]) as unknown as RelicsView)
    render(<RelicsPage/>)
    await user.click(await screen.findByRole('button', { name: /Drops unmastered/ }))
    expect(screen.getByRole('heading', { name: 'No relics drop a part you still need' })).toBeInTheDocument()
  })

  it('sorts by the chance of a needed part at the refinement held, then by radiant value', async () => {
    const user = userEvent.setup()
    render(<RelicsPage/>)
    await user.click(await screen.findByRole('button', { name: 'Need chance' }))
    // Guandao 25.33% intact, Wisp 23% flawless, Meso and Neo 2% (Meso worth more), Requiem 0%.
    expect(rowNames()).toEqual(['Lith G1', 'Axi W1', 'Meso M1', 'Neo N1', 'Requiem R1'])
  })

  it('badges a relic with what it still drops for mastery, and nothing else', async () => {
    render(<RelicsPage/>)
    await screen.findByRole('list', { name: 'Relics' })
    const row = (name: string) => screen.getByText(name).closest('.relic-row') as HTMLElement
    expect(within(row('Axi W1')).getByText('Needs 2 · 23% flaw')).toBeInTheDocument()
    expect(within(row('Lith G1')).getByText('Needs Guandao Prime Blade · 25% int')).toBeInTheDocument()
    expect(within(row('Neo N1')).getByText('Needs Nova Prime Chassis · 2% int')).toBeInTheDocument()
    expect(row('Requiem R1').querySelector('.relic-need')).toBeNull()
  })

  it('marks each needed reward in the drop table with the Prime it builds', async () => {
    const user = userEvent.setup()
    render(<RelicsPage/>)
    await user.click(await screen.findByText('Axi W1'))
    const table = screen.getByRole('table')
    const rewardRow = (name: string) => within(table).getByRole('rowheader', { name: new RegExp(name) }).closest('tr') as HTMLElement

    const chassis = rewardRow('Wisp Prime Chassis Blueprint')
    expect(chassis).toHaveClass('relic-reward-needed')
    expect(within(chassis).getByText('Wisp Prime')).toHaveClass('relic-need-for')
    expect(rewardRow('Wisp Prime Systems Blueprint')).toHaveClass('relic-reward-needed')

    const bronco = rewardRow('Bronco Prime Barrel')
    expect(bronco).not.toHaveClass('relic-reward-needed')
    expect(within(bronco).getByText('Mastered')).toBeInTheDocument()
    expect(rewardRow('Forma Blueprint')).not.toHaveClass('relic-reward-needed')

    const odds = within(table).getByRole('rowheader', { name: 'Chance of a needed part' }).closest('tr') as HTMLElement
    expect(within(odds).getAllByRole('cell').slice(2).map(cell => cell.textContent)).toEqual(['13%', '17%', '23%', '30%'])
  })

  it('counts copies still short on a part one build takes twice', async () => {
    const user = userEvent.setup()
    render(<RelicsPage/>)
    await user.click(await screen.findByText('Lith G1'))
    expect(screen.getByText('Guandao Prime · 2 short')).toHaveClass('relic-need-for')
  })

  it('reads a payload without planner fields as nothing needed', async () => {
    const { needed_parts: _parts, needed_chance: _chance, needed_held_chance: _held, needed_best_chance: _best, ...bare } = plain
    vi.mocked(getRelics).mockResolvedValue({ table_ready: true, prices_ready: true, prices_date: null, relics: [bare] } as unknown as RelicsView)
    render(<RelicsPage/>)
    expect(await screen.findByRole('button', { name: /Drops unmastered/ })).toHaveTextContent('Drops unmastered 0')
    expect(screen.getByText('Requiem R1')).toBeInTheDocument()
  })
})
