import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { getFoundrySources, type ComponentSourcesView, type FoundryEntry } from './backend'

type Sort = 'items' | 'shortfall' | 'blocking' | 'last' | 'held' | 'name'
const sortOptions: Array<[Sort, string]> = [
  ['items', 'Most items'], ['shortfall', 'Biggest shortfall'], ['blocking', 'Most blocking'],
  ['last', 'Last thing missing'], ['held', 'Most held'], ['name', 'Name'],
]

/** One item that still needs a resource. */
interface Need { item: FoundryEntry; needed: number; enough: boolean; onlyThis: boolean }

interface ResourceRow {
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
export function FoundryResources({ items, renderGuide, onOpenItem }: {
  items: FoundryEntry[]
  renderGuide: (name: string) => ReactNode
  onOpenItem: (path: string) => void
}) {
  const [search, setSearch] = useState('')
  const [sort, setSort] = useState<Sort>('items')
  const [onlyShort, setOnlyShort] = useState(false)
  const [selected, setSelected] = useState<string | null>(null)

  const rows = useMemo(() => {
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
  }, [items])

  const visible = useMemo(() => {
    const needle = search.trim().toLowerCase()
    const key: Record<Sort, (row: ResourceRow) => number> = {
      items: row => -row.needs.length,
      shortfall: row => -Math.max(0, row.needed - row.held),
      blocking: row => -row.blocking,
      last: row => -row.last,
      held: row => -row.held,
      name: () => 0,
    }
    return rows
      .filter(row => !needle || row.name.toLowerCase().includes(needle))
      .filter(row => !onlyShort || row.held < row.needed)
      .sort((a, b) => key[sort](a) - key[sort](b) || a.name.localeCompare(b.name))
  }, [rows, search, sort, onlyShort])

  const chosen = rows.find(row => row.path === selected) ?? null

  return <div className="register">
    <div className="register-controls">
      <label className="search-slot">
        <svg className="punch-glyph" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="square"><circle cx="10.5" cy="10.5" r="7"/><path d="M15.5 15.5 22 22"/></svg>
        <span className="sr-only">Search resources</span>
        <input type="search" aria-label="Search resources" placeholder="Search resources…" value={search} onChange={event => setSearch(event.target.value)}/>
      </label>
    </div>
    <div className="foundry-filters">
      <div className="sort-slot" role="group" aria-label="Sort resources">
        <span>Sort</span>
        <div className="tally">
          {sortOptions.map(([value, label]) => <button type="button" key={value} aria-pressed={sort === value} onClick={() => setSort(value)}>{label}</button>)}
        </div>
      </div>
      <div className="sort-slot" role="group" aria-label="Show">
        <span>Show</span>
        <div className="tally">
          <button type="button" aria-pressed={!onlyShort} onClick={() => setOnlyShort(false)}>All</button>
          <button type="button" aria-pressed={onlyShort} onClick={() => setOnlyShort(true)}>Short only</button>
        </div>
      </div>
    </div>
    <div className="register-bar">
      <span className="register-line">{visible.length} resources needed by gear you have not built or mastered</span>
    </div>

    <div className={chosen ? 'riven-layout open' : 'riven-layout'}>
      <ul className="resource-list" aria-label="Resources">
        {visible.map(row => {
          const short = Math.max(0, row.needed - row.held)
          return <li key={row.path}>
            <button type="button" className={selected === row.path ? 'resource-row active' : 'resource-row'} aria-pressed={selected === row.path} onClick={() => setSelected(current => current === row.path ? null : row.path)}>
              <span className="resource-name">{row.name}</span>
              <span className="relic-figure"><small>Items</small><b>{row.needs.length}</b></span>
              <span className={short ? 'relic-figure short' : 'relic-figure'}><small>Held / needed</small><b>{row.held.toLocaleString()} / {row.needed.toLocaleString()}</b></span>
              <span className="relic-figure"><small>Blocking</small><b>{row.blocking}</b></span>
              <span className={row.last ? 'relic-figure good' : 'relic-figure'}><small>Last missing</small><b>{row.last}</b></span>
            </button>
          </li>
        })}
      </ul>
      {chosen && <ResourceDetail key={chosen.path} row={chosen} renderGuide={renderGuide} onOpenItem={onOpenItem} onClose={() => setSelected(null)}/>}
    </div>
  </div>
}

function ResourceDetail({ row, renderGuide, onOpenItem, onClose }: {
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
