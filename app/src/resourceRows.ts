import type { FoundryEntry } from './backend'

/** One item that still needs a resource. */
interface Need { item: FoundryEntry; needed: number; enough: boolean; onlyThis: boolean }

export interface ResourceRow {
  path: string
  name: string
  held: number
  needed: number
  needs: Need[]
  /** Items short of this resource on their own. */
  blocking: number
  /** Items for which this is the only thing missing. */
  last: number
  /** An item using it, whose recipe lists where it drops. */
  sample: string
}

/**
 * Every resource the items you have neither built nor mastered still take, counting what their
 * unbuilt parts take, with who needs it and how short you are.
 */
export function resourceRows(items: FoundryEntry[]): ResourceRow[] {
  const byPath = new Map<string, ResourceRow>()
  for (const item of items) {
    if (item.owned || item.mastered || !item.craftable) continue
    const missingParts = item.missing_parts > 0
    const shortOf = item.total_resources.filter(resource => resource.held < resource.needed)
    for (const resource of item.total_resources) {
      const enough = resource.held >= resource.needed
      const onlyThis = !missingParts && shortOf.length === 1 && shortOf[0].path === resource.path
      const row = byPath.get(resource.path) ?? {
        path: resource.path, name: resource.name, held: resource.held, needed: 0, needs: [], blocking: 0, last: 0, sample: item.path,
      }
      row.needed += resource.needed
      row.needs.push({ item, needed: resource.needed, enough, onlyThis })
      if (!enough) row.blocking += 1
      if (onlyThis) row.last += 1
      byPath.set(resource.path, row)
    }
  }
  return [...byPath.values()]
}
