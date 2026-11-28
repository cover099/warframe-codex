import { useEffect, useMemo, useState } from 'react'
import { getFoundry, getFoundrySources, type ComponentSourcesView, type FoundryEntry } from './backend'
import { useFarmList } from './farmList'
import { formatOfferLine } from './foundryOffers'
import { WikiGuide } from './FoundryPage'

const IMAGE_BASE = 'https://raw.githubusercontent.com/WFCD/warframe-items/master/data/img/'

/** Farming list: the items you starred in the Foundry, what each still needs and where it comes from. */
export default function FarmingPage({ onOpenItem }: { onOpenItem: (path: string) => void }) {
  const [list, toggle] = useFarmList()
  const [items, setItems] = useState<FoundryEntry[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [openResource, setOpenResource] = useState<string | null>(null)

  useEffect(() => {
    let active = true
    Promise.resolve().then(getFoundry)
      .then(view => { if (active) setItems(view.items) })
      .catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [])

  const chosen = useMemo(() => (items ?? []).filter(item => list.includes(item.path)), [items, list])

  // Every resource the starred items are short of, added up.
  const resources = useMemo(() => {
    const totals = new Map<string, { name: string; held: number; needed: number; items: string[] }>()
    for (const item of chosen) {
      if (item.owned || item.mastered) continue
      for (const resource of item.total_resources) {
        const row = totals.get(resource.path) ?? { name: resource.name, held: resource.held, needed: 0, items: [] }
        row.needed += resource.needed
        row.items.push(item.name)
        totals.set(resource.path, row)
      }
    }
    return [...totals.values()].filter(row => row.held < row.needed).sort((a, b) => b.items.length - a.items.length || a.name.localeCompare(b.name))
  }, [chosen])

  const partsMissing = chosen.reduce((sum, item) => sum + (item.owned || item.mastered ? 0 : item.missing_parts), 0)

  return <section className="page" aria-labelledby="farming-title">
    <div className="mark-head">
      <h1 id="farming-title" className="mark">Farming list</h1>
      <p className="prose">Star items in the Foundry to add them here. Open this over the game with the overlay key to check what you still need mid-mission.</p>
    </div>
    {error && <p className="error-banner" role="alert">{error}</p>}
    {!items && !error && <p className="prose">Loading…</p>}
    {items && chosen.length === 0 && <p className="prose">Nothing on the list yet. Use the ☆ on any Foundry card.</p>}
    {chosen.length > 0 && <>
      <div className="af-tiles">
        <div className="af-tile"><small>Items on the list</small><b>{chosen.length}</b></div>
        <div className="af-tile"><small>Parts still missing</small><b>{partsMissing}</b></div>
        <div className="af-tile"><small>Resources short</small><b>{resources.length}</b></div>
        <div className="af-tile"><small>Ready to build</small><b>{chosen.filter(item => item.ready && !item.owned).length}</b></div>
      </div>

      <h2 className="arby-heading">Items</h2>
      <ul className="farm-items">
        {chosen.map(item => <FarmItem key={item.path} item={item} onOpen={() => onOpenItem(item.path)} onRemove={() => toggle(item.path)}/>)}
      </ul>

      {resources.length > 0 && <>
        <h2 className="arby-heading">Resources to farm</h2>
        <ul className="timer-list">
          {resources.map(row => <li key={row.name} className="farm-resource">
            <button type="button" className="farm-resource-head" aria-expanded={openResource === row.name} onClick={() => setOpenResource(current => current === row.name ? null : row.name)}>
              <span><b>{row.name}</b><small>for {row.items.join(', ')}</small></span>
              <span className="timer-left">{row.held.toLocaleString()} / {row.needed.toLocaleString()}</span>
            </button>
            {openResource === row.name && <WikiGuide title={row.name} heading="How to get" empty="The wiki has no how-to-get section for this." compact/>}
          </li>)}
        </ul>
      </>}
    </>}
  </section>
}

function FarmItem({ item, onOpen, onRemove }: { item: FoundryEntry; onOpen: () => void; onRemove: () => void }) {
  const [sources, setSources] = useState<ComponentSourcesView[] | null>(null)
  const done = item.owned || item.mastered
  const missing = item.components.filter(part => part.role !== 'resource' && part.held < part.needed)

  useEffect(() => {
    if (done || (item.craftable && missing.length === 0)) return
    let active = true
    Promise.resolve().then(() => getFoundrySources(item.path)).then(next => { if (active) setSources(next) }).catch(() => {})
    return () => { active = false }
    // The parts missing only change with a new sync, which reloads the page.
  }, [item.path, item.craftable, done, missing.length])

  // Where a part comes from, in one short line: the best relic you hold, a direct vendor/lab, or the best drop.
  const where = (path: string) => {
    const source = sources?.find(entry => entry.path === path)
    if (!source) return null
    const held = source.relics.filter(relic => relic.held > 0).sort((a, b) => b.chances[3] - a.chances[3])[0]
    if (held) return `You hold ${held.relic} (${held.chances[0]}% intact)`
    const relic = [...source.relics].sort((a, b) => Number(a.vaulted) - Number(b.vaulted) || b.chances[0] - a.chances[0])[0]
    const mission = [...source.missions].sort((a, b) => b.chance - a.chance)[0]
    const bits = [
      source.offers[0] && formatOfferLine(source.offers[0]),
      mission && `${mission.location} (${mission.chance}%)`,
      relic && `${relic.relic}${relic.vaulted ? ' (vaulted)' : ''}`,
      source.platinum !== null && `about ${source.platinum}p on the market`,
    ].filter(Boolean)
    return bits.length ? bits.join(' · ') : null
  }
  const wholeOffer = !item.craftable ? sources?.find(entry => entry.path === item.path)?.offers[0] : undefined

  return <li className={done ? 'farm-item done' : 'farm-item'}>
    <div className="farm-item-head">
      {item.image_name && <img src={IMAGE_BASE + item.image_name} alt="" loading="lazy"/>}
      <div>
        <h3>{item.name}</h3>
        <span className="af-sub">{done ? (item.mastered ? 'Mastered: done' : 'Built: level it to master') : !item.craftable ? (wholeOffer ? formatOfferLine(wholeOffer) : 'Not crafted: see how to get') : item.ready ? 'Ready to build' : `${item.missing_parts} parts, ${item.missing_resources} resources missing`}</span>
      </div>
      <div className="farm-item-actions">
        <button type="button" className="stamp" onClick={onOpen}>Open in Foundry</button>
        <button type="button" className="af-star" aria-pressed="true" aria-label={`Remove ${item.name} from the farming list`} onClick={onRemove}>★</button>
      </div>
    </div>
    {!done && missing.length > 0 && <ul className="farm-parts">
      {missing.map(part => {
        const line = where(part.path)
        return <li key={part.path}>
          <span className="farm-part-name">{part.name}{part.needed > 1 && ` ${part.held}/${part.needed}`}</span>
          <small>{line ?? (sources ? 'See its how-to-get in the Foundry' : 'Looking up sources…')}</small>
        </li>
      })}
    </ul>}
  </li>
}
