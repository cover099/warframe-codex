import { useEffect, useMemo, useState } from 'react'
import { getFoundry, type AppView, type CollectionItem, type FoundryEntry } from './backend'
import { ResourceDetail } from './FoundryResources'
import { resourceRows, type ResourceRow } from './foundryResources'
import { WikiGuide } from './FoundryPage'

type Filter = 'all' | 'owned' | 'needed' | 'short'
type Sort = 'name' | 'owned' | 'needed'

function short(value: number) {
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`
  if (value >= 10_000) return `${(value / 1000).toFixed(1)}K`
  return value.toLocaleString()
}

/** Resources: every resource held and how many all your unbuilt, unmastered items still need, and Archon shards. */
export default function ResourcesPage({ view, tab, onOpenItem }: { view: AppView; tab: 'resources' | 'shards'; onOpenItem: (path: string) => void }) {
  return tab === 'shards' ? <ArchonShards items={view.collection.items}/> : <ResourceInventory items={view.collection.items} onOpenItem={onOpenItem}/>
}

function ResourceInventory({ items, onOpenItem }: { items: CollectionItem[]; onOpenItem: (path: string) => void }) {
  const [foundry, setFoundry] = useState<FoundryEntry[] | null>(null)
  const [filter, setFilter] = useState<Filter>('owned')
  const [sort, setSort] = useState<Sort>('name')
  const [search, setSearch] = useState('')
  const [selected, setSelected] = useState<string | null>(null)

  useEffect(() => {
    let active = true
    Promise.resolve().then(getFoundry).then(next => { if (active) setFoundry(next.items) }).catch(() => {})
    return () => { active = false }
  }, [])

  // What every item you have neither built nor mastered still takes, by resource name.
  const needed = useMemo(() => new Map(resourceRows(foundry ?? []).map(row => [row.name, row])), [foundry])

  const rows = useMemo(() => {
    const held = new Map<string, CollectionItem>()
    for (const item of items) if (item.category === 'resource' && !item.id.includes('ArchonCrystal')) held.set(item.name, item)
    const names = new Set([...held.keys(), ...needed.keys()])
    const query = search.trim().toLowerCase()
    return [...names].map(name => {
      const item = held.get(name)
      const need = needed.get(name)
      return { name, image: item?.image_url, owned: item?.quantity ?? need?.held ?? 0, needed: need?.needed ?? 0, items: need?.needs.length ?? 0, row: need }
    })
      .filter(row => !query || row.name.toLowerCase().includes(query))
      .filter(row => filter === 'all' || (filter === 'owned' ? row.owned > 0 : filter === 'needed' ? row.needed > 0 : row.needed > row.owned))
      .sort((a, b) => sort === 'owned' ? b.owned - a.owned : sort === 'needed' ? b.needed - a.needed : a.name.localeCompare(b.name))
  }, [items, needed, search, filter, sort])

  // A resource nothing needs still gets a panel: its guide and drops, with no "needed by" list.
  const pick = rows.find(row => row.name === selected)
  const chosen: ResourceRow | null = !pick ? null : pick.row ?? { path: '', name: pick.name, held: pick.owned, needed: 0, needs: [], blocking: 0, last: 0, sample: '' }

  return <section className="page" aria-labelledby="resources-title">
    <div className="mark-head">
      <h1 id="resources-title" className="mark">Resource inventory</h1>
      <p className="prose">Every resource you hold, and how many of each the items you have neither built nor mastered still need.</p>
    </div>
    <div className="af-controls">
      <div className="tally" role="group" aria-label="Show">
        {([['all', 'All resources'], ['owned', 'Owned'], ['needed', 'Needed'], ['short', 'Short of']] as const).map(([value, label]) =>
          <button type="button" key={value} aria-pressed={filter === value} onClick={() => setFilter(value)}>{label}</button>)}
      </div>
      <label className="search-slot"><input type="search" value={search} onChange={event => setSearch(event.target.value)} placeholder="Search resources by name" aria-label="Search resources"/></label>
      <select value={sort} onChange={event => setSort(event.target.value as Sort)} aria-label="Sort">
        <option value="name">Name</option><option value="owned">Most owned</option><option value="needed">Most needed</option>
      </select>
    </div>
    {!foundry && <p className="register-line">Working out what your unbuilt items need…</p>}
    <p className="register-line">{rows.length} resources</p>
    <div className={chosen ? 'af-split' : undefined}>
    <ul className="af-grid">
      {rows.map(row => <li key={row.name}><button type="button" className={selected === row.name ? 'af-card af-pick current' : 'af-card af-pick'} style={{ width: '100%' }} onClick={() => setSelected(current => current === row.name ? null : row.name)}>
        {row.image ? <img src={row.image} alt="" loading="lazy"/> : <span className="af-sub">No picture</span>}
        <h3>{row.name}</h3>
        <span className="af-big">{short(row.owned)}<small>owned</small></span>
        <div className="af-rows">
          <span>All unlocks <b className={row.needed === 0 ? undefined : row.owned >= row.needed ? 'good' : 'short'}>
            {row.needed === 0 ? 'Not needed' : row.owned >= row.needed ? `✓ ${short(row.needed)} to keep` : `${short(row.needed - row.owned)} short`}</b></span>
          {row.needed > 0 && <span>Needed by <b>{row.items} {row.items === 1 ? 'item' : 'items'}</b></span>}
        </div>
        <span className="af-sub">Sources &amp; details ›</span>
      </button></li>)}
    </ul>
    {chosen && <div className="af-detail"><ResourceDetail key={chosen.name} row={chosen}
      renderGuide={name => <WikiGuide title={name} heading="How to get" empty="The wiki has no how-to-get section for this." compact/>}
      onOpenItem={onOpenItem} onClose={() => setSelected(null)}/></div>}
    </div>
    {foundry && rows.length === 0 && <p className="prose">Nothing matches.</p>}
  </section>
}

const SHARD_COLOURS = ['Crimson', 'Azure', 'Amber', 'Emerald', 'Topaz', 'Violet'] as const

function ArchonShards({ items }: { items: CollectionItem[] }) {
  const shards = items.filter(item => item.id.includes('ArchonCrystal'))
  const count = (colour: string, tauforged: boolean) => shards
    .filter(item => item.name.includes(colour) && item.name.includes('Tauforged') === tauforged)
    .reduce((sum, item) => sum + item.quantity, 0)
  const image = (colour: string) => shards.find(item => item.name.includes(colour) && !item.name.includes('Tauforged'))?.image_url
  const total = shards.reduce((sum, item) => sum + item.quantity, 0)
  return <section className="page" aria-labelledby="shards-title">
    <div className="mark-head">
      <h1 id="shards-title" className="mark">Archon shards</h1>
      <p className="prose">Loose shards in your inventory, not the ones already slotted into a Warframe.</p>
    </div>
    <div className="af-tiles">
      <div className="af-tile"><small>Shards held</small><b>{total}</b></div>
      <div className="af-tile"><small>Tauforged</small><b>{SHARD_COLOURS.reduce((sum, colour) => sum + count(colour, true), 0)}</b></div>
    </div>
    <ul className="af-grid">
      {SHARD_COLOURS.map(colour => <li key={colour} className="af-card">
        {image(colour) ? <img src={image(colour)} alt="" loading="lazy"/> : null}
        <h3>{colour}</h3>
        <span className="af-big">{count(colour, false)}<small>normal</small></span>
        <div className="af-rows"><span>Tauforged <b className={count(colour, true) ? 'good' : undefined}>{count(colour, true)}</b></span></div>
      </li>)}
    </ul>
  </section>
}
