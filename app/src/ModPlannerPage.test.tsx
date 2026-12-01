import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { AppView, ModPlannerView } from './backend'
import { getModPlanner } from './backend'
import ModPlannerPage from './ModPlannerPage'

vi.mock('./backend', () => ({
  getModPlanner: vi.fn(),
  getWikiGuide: vi.fn(() => Promise.resolve({ title: '', lines: [] })),
}))

function viewWith(items: AppView['collection']['items']): AppView {
  return {
    collection: { items, snapshot: null, total: items.length, filtered: items.length },
    health: {} as AppView['health'],
    reward: { cards: [], active: false, notice: null },
    market_account: {} as AppView['market_account'],
  } as unknown as AppView
}

const PLANNER: ModPlannerView = {
  endo: 50_000,
  credits: 2_000_000,
  mods: [
    {
      unique_name: '/Lotus/Upgrades/Mods/Warframe/AvatarHealthMaxMod',
      name: 'Vitality',
      kind: 'Warframe Mod',
      rarity: 'Common',
      max_rank: 10,
      image: null,
      tradable: true,
      arcane: false,
    },
    {
      unique_name: '/Lotus/Upgrades/CosmeticEnhancers/Utility/GolemArcaneEnergize',
      name: 'Arcane Energize',
      kind: 'Warframe Arcane',
      rarity: 'Legendary',
      max_rank: 5,
      image: null,
      tradable: true,
      arcane: true,
      r0_platinum: 25,
      max_platinum: 500,
    },
    {
      unique_name: '/Lotus/Upgrades/CosmeticEnhancers/Offensive/ZawArcaneContagion',
      name: 'Exodia Contagion',
      kind: 'Zaw Arcane',
      rarity: 'Rare',
      max_rank: 3,
      image: null,
      tradable: true,
      arcane: true,
    },
  ],
}

beforeEach(() => {
  localStorage.clear()
  vi.mocked(getModPlanner).mockResolvedValue(PLANNER)
})

afterEach(() => {
  cleanup()
})

describe('ModPlannerPage with Arcanes', () => {
  it('shows mods and arcanes, calculates R0 arcane copy shortfalls across stacks, and filters by category', async () => {
    const view = viewWith([
      {
        id: '/Lotus/Upgrades/Mods/Warframe/AvatarHealthMaxMod#8',
        name: 'Vitality',
        category: 'mod',
        quantity: 1,
        rank: 8,
        max_rank: 10,
        mastered: false,
        live: false,
        priceable: true,
      },
      // 1x Rank 3 (10 R0 equiv) + 4x Rank 0 (4 R0 equiv) = 14/21 R0 equiv -> 7 needed
      {
        id: '/Lotus/Upgrades/CosmeticEnhancers/Utility/GolemArcaneEnergize#3',
        name: 'Arcane Energize',
        category: 'arcane',
        quantity: 1,
        rank: 3,
        max_rank: 5,
        mastered: false,
        live: false,
        priceable: true,
      },
      {
        id: '/Lotus/Upgrades/CosmeticEnhancers/Utility/GolemArcaneEnergize',
        name: 'Arcane Energize',
        category: 'arcane',
        quantity: 4,
        rank: 0,
        max_rank: 5,
        mastered: false,
        live: false,
        priceable: true,
      },
      // 10x Rank 0 of a Rank-3 arcane (10 R0 equiv needed) -> Ready to fuse to max
      {
        id: '/Lotus/Upgrades/CosmeticEnhancers/Offensive/ZawArcaneContagion',
        name: 'Exodia Contagion',
        category: 'arcane',
        quantity: 10,
        rank: 0,
        max_rank: 3,
        mastered: false,
        live: false,
        priceable: true,
      },
    ])

    render(<ModPlannerPage view={view} />)
    await act(async () => {})

    expect(screen.getByRole('heading', { name: 'Mods & Arcanes' })).toBeInTheDocument()
    expect(screen.getByText('3 mods & arcanes')).toBeInTheDocument()
    expect(screen.getByText('7 more R0 copies to max')).toBeInTheDocument()
    expect(screen.getByText('14 / 21 R0 copies')).toBeInTheDocument()
    expect(screen.getByText('R0 25p · Max 500p')).toBeInTheDocument()
    expect(screen.getByText('Est. ~175p to finish')).toBeInTheDocument()
    expect(screen.getByText('Ready to fuse to max')).toBeInTheDocument()
    expect(screen.getByText('10 / 10 R0 copies')).toBeInTheDocument()

    // Filter to Arcanes only
    const scopeGroup = screen.getByRole('group', { name: 'Category' })
    fireEvent.click(within(scopeGroup).getByRole('button', { name: 'Arcanes (2)' }))
    expect(screen.getByText('2 arcanes')).toBeInTheDocument()
    expect(screen.queryByText('Vitality')).not.toBeInTheDocument()
    expect(screen.getByText('Arcane Energize')).toBeInTheDocument()

    // Filter to Ready to fuse -> only Exodia Contagion (10/10 R0) matches
    const showGroup = screen.getByRole('group', { name: 'Show' })
    fireEvent.click(within(showGroup).getByRole('button', { name: 'Ready to fuse' }))
    expect(screen.getByText('1 arcanes')).toBeInTheDocument()
    expect(screen.getByText('Exodia Contagion')).toBeInTheDocument()
    expect(screen.queryByText('Arcane Energize')).not.toBeInTheDocument()
    fireEvent.click(within(showGroup).getByRole('button', { name: 'All' }))

    // Star Arcane Energize into the upgrade plan and verify planned R0 count and est. plat
    fireEvent.click(screen.getByRole('button', { name: 'Plan Arcane Energize' }))
    const planAside = screen.getByRole('complementary', { name: 'Upgrade details and plan' })
    expect(within(planAside).getByText(/7 R0 arcane copies needed \(~175p\)/)).toBeInTheDocument()
    expect(within(planAside).getByText('14/21 R0 · 7 needed (~175p)')).toBeInTheDocument()
  })
})
