import { useEffect, useMemo, useState } from 'react'
import { getArsenal, getRivenPrices, type ArsenalItem, type ArsenalView, type RivenPrices } from './backend'

const IMAGE_BASE = 'https://raw.githubusercontent.com/WFCD/warframe-items/master/data/img/'
const sections: Array<[string, string]> = [
  ['all', 'All'], ['warframe', 'Warframes'], ['primary', 'Primary'], ['secondary', 'Secondary'], ['melee', 'Melee'],
  ['companion', 'Companions'], ['archwing', 'Archwing'], ['archgun', 'Arch-guns'], ['necramech', 'Necramechs'], ['amp', 'Amps'],
]
/** The sections whose gear takes rivens. */
const RIVEN_SECTIONS = new Set(['primary', 'secondary', 'melee', 'archgun'])
type Sort = 'name' | 'rank' | 'forma'

export default function ArsenalPage() {
  const [data, setData] = useState<ArsenalView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [section, setSection] = useState('all')
  const [search, setSearch] = useState('')
  const [sort, setSort] = useState<Sort>('name')
  const [onlyRivens, setOnlyRivens] = useState(false)
  const [selected, setSelected] = useState<string | null>(null)

  useEffect(() => {
    let active = true
    Promise.resolve()
      .then(() => getArsenal())
      .then(next => { if (active) setData(next) })
      .catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [])

  const visible = useMemo(() => {
    const needle = search.trim().toLowerCase()
    return (data?.items ?? [])
      .filter(item => section === 'all' || item.section === section)
      .filter(item => !onlyRivens || item.has_riven)
      .filter(item => !needle || item.name.toLowerCase().includes(needle) || (item.custom_name ?? '').toLowerCase().includes(needle)
        || item.loadouts.some(loadout => loadout.slots.some(slot => slot.name.toLowerCase().includes(needle))))
      .sort((a, b) => sort === 'rank' ? (b.rank ?? 0) - (a.rank ?? 0) || a.name.localeCompare(b.name)
        : sort === 'forma' ? b.forma - a.forma || a.name.localeCompare(b.name)
          : a.name.localeCompare(b.name))
  }, [data, section, search, sort, onlyRivens])
  const chosen = data?.items.find(item => item.id === selected) ?? null

  return <section className="page" aria-labelledby="arsenal-title">
    <div className="mark-head">
      <h1 id="arsenal-title" className="mark">Arsenal</h1>
      <p className="prose">Your frames and weapons as you have them set up: loadouts, mods, rivens, forma and shards, with riven prices for every weapon.</p>
    </div>
    {error && <p className="error-banner" role="alert">{error}</p>}
    {!data
      ? !error && <p className="prose">Loading the arsenal…</p>
      : data.synced_unix === null
        ? <div className="empty-state"><span className="void-mark" aria-hidden="true"/><h2>Your arsenal is read on the next sync</h2><p>Refresh the inventory once under Full access with Warframe running.</p></div>
        : <div className="register">
          <div className="tally foundry-tabs" role="group" aria-label="Category">
            {sections.map(([value, label]) => <button type="button" key={value} aria-pressed={section === value} onClick={() => setSection(value)}>{label}</button>)}
          </div>
          <div className="register-controls">
            <label className="search-slot">
              <svg className="punch-glyph" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="square"><circle cx="10.5" cy="10.5" r="7"/><path d="M15.5 15.5 22 22"/></svg>
              <span className="sr-only">Search the arsenal</span>
              <input type="search" aria-label="Search the arsenal" placeholder="Search gear or mods…" value={search} onChange={event => setSearch(event.target.value)}/>
            </label>
          </div>
          <div className="foundry-filters">
            <div className="sort-slot" role="group" aria-label="Sort"><span>Sort</span><div className="tally">
              {([['name', 'Name'], ['rank', 'Rank'], ['forma', 'Forma']] as const).map(([value, label]) => <button type="button" key={value} aria-pressed={sort === value} onClick={() => setSort(value)}>{label}</button>)}
            </div></div>
            <div className="sort-slot" role="group" aria-label="Rivens"><span>Rivens</span><div className="tally">
              <button type="button" aria-pressed={!onlyRivens} onClick={() => setOnlyRivens(false)}>Any</button>
              <button type="button" aria-pressed={onlyRivens} onClick={() => setOnlyRivens(true)}>With a riven</button>
            </div></div>
          </div>
          <div className="register-bar"><span className="register-line">{visible.length} of {data.items.length} · read {new Date(data.synced_unix * 1000).toLocaleString()}</span></div>

          <div className={chosen ? 'riven-layout open' : 'riven-layout'}>
            <ul className="foundry-grid" aria-label="Arsenal">
              {visible.map(item => <li key={item.id}>
                <button type="button" className={selected === item.id ? 'foundry-card active' : 'foundry-card'} aria-pressed={selected === item.id} onClick={() => setSelected(current => current === item.id ? null : item.id)}>
                  <span className="foundry-art">{item.image_name && <img src={IMAGE_BASE + item.image_name} alt="" loading="lazy"/>}</span>
                  <span className="foundry-name">{item.custom_name ?? item.name}</span>
                  <span className="foundry-level">{item.rank !== null ? `Rank ${item.rank}/${item.max_rank}` : 'Unranked'}{item.forma ? ` · ${item.forma} forma` : ''}</span>
                  <span className="foundry-badges">
                    {item.catalyst && <em className="badge-owned">{item.section === 'warframe' ? 'Reactor' : 'Catalyst'}</em>}
                    {item.has_riven && <em className="badge-riven">Riven</em>}
                    {item.incarnon && <em className="badge-mastered">Incarnon</em>}
                  </span>
                </button>
              </li>)}
            </ul>
            {chosen && <ArsenalDetail key={chosen.id} item={chosen} onClose={() => setSelected(null)}/>}
          </div>

          <details className="arsenal-fields">
            <summary>Fields available on your gear ({data.seen_fields.length})</summary>
            <p className="book-note">What each frame and weapon entry in your inventory carries. Names only; useful for deciding what else to show.</p>
            <p className="arsenal-field-list">{data.seen_fields.join(', ')}</p>
          </details>
        </div>}
  </section>
}

function ArsenalDetail({ item, onClose }: { item: ArsenalItem; onClose: () => void }) {
  const [loadout, setLoadout] = useState(0)
  const chosen = item.loadouts[loadout] ?? item.loadouts[0]
  const flags = [
    item.catalyst && (item.section === 'warframe' ? 'Orokin Reactor' : 'Orokin Catalyst'),
    item.exilus && 'Exilus',
    item.arcane_slot && 'Arcane slot',
    item.incarnon && 'Incarnon',
    item.gilded && 'Gilded',
  ].filter(Boolean)

  return <aside className="riven-detail foundry-detail" aria-label={item.name}>
    <div className="riven-detail-head">
      {item.image_name ? <img src={IMAGE_BASE + item.image_name} alt=""/> : <span/>}
      <div>
        <h2>{item.custom_name ?? item.name}{item.custom_name && <small> {item.name}</small>}</h2>
        <dl className="riven-facts">
          <div><dt>Rank</dt><dd>{item.rank ?? 0}/{item.max_rank}</dd></div>
          <div><dt>Forma</dt><dd>{item.forma}</dd></div>
        </dl>
        {flags.length > 0 && <p className="book-note">{flags.join(' · ')}</p>}
      </div>
      <button type="button" className="riven-close" aria-label="Close" onClick={onClose}>×</button>
    </div>

    {item.shards.length > 0 && <section className="foundry-totals" aria-label="Archon Shards">
      <h3 className="foundry-subhead">Archon Shards</h3>
      <ul className="arsenal-slots">{item.shards.map((shard, index) => <li key={index}><span>{shard}</span></li>)}</ul>
    </section>}

    {item.loadouts.length > 0
      ? <section className="foundry-totals" aria-label="Loadout">
        <h3 className="foundry-subhead">Loadout</h3>
        {item.loadouts.length > 1 && <div className="tally" role="group" aria-label="Config">
          {item.loadouts.map((entry, index) => <button type="button" key={index} aria-pressed={loadout === index} onClick={() => setLoadout(index)}>{entry.name ?? `Config ${'ABC'[index] ?? index + 1}`}</button>)}
        </div>}
        <ul className="arsenal-slots">
          {chosen.slots.map((slot, index) => <li key={index} className={`slot-${slot.kind}`}>
            <span>{slot.name}</span>
            <small>{slot.kind === 'riven' ? 'Riven' : slot.kind === 'arcane' ? 'Arcane' : ''} Rank {slot.rank}{slot.max_rank !== null ? `/${slot.max_rank}` : ''}</small>
            {slot.riven && <ul className="arsenal-riven">
              {slot.riven.stats.map(stat => <li key={stat.tag + String(stat.curse)} className={stat.curse ? 'curse' : undefined}>
                <span className="riven-grade">{stat.grade}</span> {stat.label}
              </li>)}
            </ul>}
          </li>)}
        </ul>
      </section>
      : <p className="book-note">Nothing slotted.</p>}

    {RIVEN_SECTIONS.has(item.section) && <RivenMarket path={item.path}/>}
  </aside>
}

/** Current riven listings for the weapon, fetched when it is opened. */
function RivenMarket({ path }: { path: string }) {
  const [prices, setPrices] = useState<RivenPrices | null | undefined>(undefined)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    let active = true
    Promise.resolve()
      .then(() => getRivenPrices(path, true))
      .then(next => { if (active) setPrices(next) })
      .catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [path])
  return <section className="foundry-totals" aria-label="Riven prices">
    <h3 className="foundry-subhead">Rivens on warframe.market</h3>
    {error
      ? <p className="book-note">Prices unavailable: {error}</p>
      : prices === undefined
        ? <p className="book-note">Loading listings…</p>
        : prices === null
          ? <p className="book-note">warframe.market lists no rivens for this weapon.</p>
          : <>
            <p className="book-note">
              Cheapest {prices.cheapest[0] ? <b>{prices.cheapest[0].price}p</b> : '–'}
              {' · '}in game {prices.cheapest_ingame[0] ? <b>{prices.cheapest_ingame[0].price}p</b> : '–'}
              {' · '}{prices.listed} listed
            </p>
            <ul className="foundry-missions">
              {prices.cheapest_ingame.slice(0, 5).map(listing => <li key={listing.id}>
                <span><span className="seller-dot ingame"/> {listing.seller}: {listing.name} ({listing.stats.map(stat => stat.name).join(', ')})</span>
                <b>{listing.price}p</b>
              </li>)}
            </ul>
          </>}
  </section>
}
