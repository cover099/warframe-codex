import { useEffect, useState, type ReactNode } from 'react'
import { getFoundrySources, type ComponentSourcesView, type FoundryEntry } from './backend'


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

export function ResourceDetail({ row, renderGuide, onOpenItem, onClose }: {
  row: ResourceRow
  renderGuide: (name: string) => ReactNode
  onOpenItem: (path: string) => void
  onClose: () => void
}) {
  const [drops, setDrops] = useState<ComponentSourcesView | null>(null)
  useEffect(() => {
    let active = true
    Promise.resolve()
      .then(() => getFoundrySources(row.sample))
      .then(sources => { if (active) setDrops(sources?.find(source => source.path === row.path) ?? null) })
      .catch(() => {})
    return () => { active = false }
  }, [row.sample, row.path])
  // The items this alone holds up first, then those short of it, then the rest; frames first.
  const needs = [...row.needs].sort((a, b) =>
    Number(b.onlyThis) - Number(a.onlyThis)
    || Number(a.enough) - Number(b.enough)
    || Number(b.item.tab === 'warframe') - Number(a.item.tab === 'warframe')
    || a.item.name.localeCompare(b.item.name))
  const short = Math.max(0, row.needed - row.held)

  return <aside className="riven-detail foundry-detail" aria-label={row.name}>
    <div className="riven-detail-head">
      <span/>
      <div>
        <h2>{row.name}</h2>
        <dl className="riven-facts">
          <div><dt>Held</dt><dd>{row.held.toLocaleString()}</dd></div>
          <div><dt>Needed</dt><dd>{row.needed.toLocaleString()}</dd></div>
          {short > 0 && <div><dt>Short</dt><dd>{short.toLocaleString()}</dd></div>}
          <div><dt>Items</dt><dd>{row.needs.length}</dd></div>
        </dl>
      </div>
      <button type="button" className="riven-close" aria-label="Close resource details" onClick={onClose}>×</button>
    </div>

    {renderGuide(row.name)}

    {drops && drops.missions.length > 0 && <section className="foundry-totals" aria-label="Drop locations">
      <h3 className="foundry-subhead">Drops</h3>
      <ul className="foundry-missions">
        {drops.missions.slice(0, 8).map(mission => <li key={mission.location}><span>{mission.location}</span><b>{mission.chance}%</b></li>)}
      </ul>
    </section>}

    <section className="foundry-totals" aria-label="Items that need it">
      <h3 className="foundry-subhead">Needed by</h3>
      <ul className="resource-needs">
        {needs.map(need => <li key={need.item.path} className={need.enough ? 'enough' : 'short'}>
          <button type="button" onClick={() => onOpenItem(need.item.path)}>
            <span>{need.item.name}{need.onlyThis && <em> last thing missing</em>}</span>
            <b>{need.needed.toLocaleString()}</b>
          </button>
        </li>)}
      </ul>
    </section>
  </aside>
}
