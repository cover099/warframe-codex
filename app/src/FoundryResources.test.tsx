import { cleanup, render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { FoundryEntry } from './backend'
import { FoundryResources } from './FoundryResources'

vi.mock('./backend', () => ({ getFoundrySources: vi.fn(() => new Promise(() => {})) }))
afterEach(cleanup)

const NITAIN = '/Lotus/Types/Items/MiscItems/Alertium'
function item(name: string, overrides: Partial<FoundryEntry>): FoundryEntry {
  return {
    path: `/Lotus/${name}`, name, tab: 'warframe', prime: true, vaulted: false, image_name: null, mastery_req: 0,
    credits: 0, total_credits: 0, owned: false, mastered: false, rank: null, max_rank: 30, xp_per_rank: 200,
    craftable: true, ready: false, missing_parts: 0, missing_resources: 0, components: [], total_resources: [],
    plat_to_finish: null, relic_odds: null, ...overrides,
  }
}

describe('resources', () => {
  it('counts only gear neither built nor mastered, and flags what one resource alone holds up', async () => {
    const nitain = (needed: number) => ({ path: NITAIN, name: 'Nitain Extract', needed, held: 4 })
    render(<FoundryResources
      items={[
        // Only Nitain stands in the way: the last thing missing.
        item('Vauban Prime', { total_resources: [nitain(20)] }),
        // Short of Nitain, but also missing a part.
        item('Gauss Prime', { missing_parts: 1, total_resources: [nitain(5)] }),
        // Enough Nitain for this one on its own.
        item('Akbronco Prime', { tab: 'secondary', total_resources: [nitain(2)] }),
        // Built or mastered: not counted.
        item('Ash Prime', { owned: true, total_resources: [nitain(50)] }),
        item('Mesa Prime', { mastered: true, total_resources: [nitain(50)] }),
      ]}
      renderGuide={() => null}
      onOpenItem={vi.fn()}
    />)
    const row = screen.getByRole('button', { name: /Nitain Extract/ })
    expect(within(row).getByText('3')).toBeInTheDocument()
    expect(within(row).getByText('4 / 27')).toBeInTheDocument()
    expect(within(row).getByText('2')).toBeInTheDocument()
    expect(within(row).getByText('1')).toBeInTheDocument()

    await userEvent.click(row)
    const needs = screen.getByRole('region', { name: 'Items that need it' })
    const names = within(needs).getAllByRole('button').map(button => button.textContent)
    expect(names[0]).toContain('Vauban Prime')
    expect(names[0]).toContain('last thing missing')
    expect(names.at(-1)).toContain('Akbronco Prime')
  })
})
