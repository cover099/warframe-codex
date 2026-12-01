import { afterEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import QuickSearchModal, { type QuickSearchSelection } from './QuickSearchModal'
import type { AppView } from './backend'

afterEach(() => cleanup())

const mockView = {
  collection: {
    total_entries: 2,
    items: [
      { id: '/Lotus/Upgrades/CosmeticEnhancers/Utility/ArcaneEnergize#3', name: 'Arcane Energize', category: 'arcane', quantity: 1, mastered: false, rank: 3, platinum: 120, live: false, priceable: true },
      { id: '/Lotus/Powersuits/Excalibur/ExcaliburPrime', name: 'Excalibur Prime', category: 'frame', quantity: 1, mastered: true, live: false, priceable: false },
    ],
  },
  mastery: { available: true, items: [], totals: [] },
} as unknown as AppView

const pages = [
  { id: 'foundry', label: 'Foundry', group: 'Progress' },
  { id: 'timers', label: 'Timers & Weekly', group: 'Progress' },
  { id: 'modplanner', label: 'Mods & Arcanes', group: 'Tools' },
]

describe('QuickSearchModal', () => {
  it('routes arcanes to Mods & Arcanes and warframes to Foundry', () => {
    const onSelect = vi.fn<(sel: QuickSearchSelection) => void>()
    const onClose = vi.fn()
    render(<QuickSearchModal open={true} view={mockView} pages={pages} onClose={onClose} onSelect={onSelect} />)

    const input = screen.getByRole('searchbox', { name: 'Quick search' })
    fireEvent.change(input, { target: { value: 'Energize' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    expect(onSelect).toHaveBeenCalledWith({ kind: 'modplanner', query: 'Arcane Energize' })
    expect(onClose).toHaveBeenCalled()

    onSelect.mockClear()
    fireEvent.change(input, { target: { value: 'Excalibur Prime' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    expect(onSelect).toHaveBeenCalledWith({ kind: 'foundry', path: '/Lotus/Powersuits/Excalibur/ExcaliburPrime', name: 'Excalibur Prime' })
  })
})
