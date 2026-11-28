import { useEffect, useState, type ReactNode } from 'react'
import { getFoundrySources, type ComponentSourcesView } from './backend'
import type { ResourceRow } from './foundryResources'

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
