import { useEffect, useMemo, useState } from 'react'
import { getRivenPrices, getRivenWeapons, type AppView, type RivenPrices, type RivenWeapon } from './backend'
import { ListingTable } from './RivensPage'

/** Veiled rivens: the rivens you hold still veiled, by type. */
export function VeiledRivensPage({ view }: { view: AppView }) {
  const veiled = view.collection.items.filter(item => item.id.includes('/Randomized/Raw'))
  const total = veiled.reduce((sum, item) => sum + item.quantity, 0)
  const value = veiled.reduce((sum, item) => sum + (item.platinum ?? 0) * item.quantity, 0)
  return <section className="page" aria-labelledby="veiled-title">
    <div className="mark-head">
      <h1 id="veiled-title" className="mark">Veiled rivens</h1>
      <p className="prose">Veiled rivens you hold, by type, with what each sold for on warframe.market where it has a price.</p>
    </div>
    <div className="af-tiles">
      <div className="af-tile"><small>Veiled rivens</small><b>{total}</b></div>
      {value > 0 && <div className="af-tile"><small>Worth about</small><b>{value.toLocaleString()}<small>platinum</small></b></div>}
    </div>
    {veiled.length === 0
      ? <p className="prose">No veiled rivens in your last inventory read.</p>
      : <ul className="af-grid">
        {veiled.map(item => <li key={item.id} className="af-card">
          {item.image_url && <img src={item.image_url} alt="" loading="lazy"/>}
          <h3>{item.name}</h3>
          <span className="af-big">{item.quantity}<small>held</small></span>
          <div className="af-rows"><span>Each <b>{item.platinum ? `${item.platinum}p` : '–'}</b></span></div>
        </li>)}
      </ul>}
  </section>
}

const KINDS = ['All', 'Rifle', 'Shotgun', 'Pistol', 'Melee', 'Kitgun', 'Zaw', 'Arch-Gun'] as const

/** Finder: any weapon's riven prices on warframe.market, without owning one. */
export function RivenFinderPage() {
  const [weapons, setWeapons] = useState<RivenWeapon[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [kind, setKind] = useState<(typeof KINDS)[number]>('All')
  const [search, setSearch] = useState('')
  const [picked, setPicked] = useState<RivenWeapon | null>(null)
  const [prices, setPrices] = useState<RivenPrices | null | undefined | { error: string }>(undefined)

  useEffect(() => {
    let active = true
    Promise.resolve().then(getRivenWeapons).then(next => { if (active) setWeapons(next) }).catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [])

  useEffect(() => {
    if (!picked) return
    let active = true
    setPrices(undefined)
    Promise.resolve().then(() => getRivenPrices(picked.path, true))
      .then(next => { if (active) setPrices(next) })
      .catch(reason => { if (active) setPrices({ error: String(reason) }) })
    return () => { active = false }
  }, [picked])

  const query = search.trim().toLowerCase()
  const list = useMemo(() => (weapons ?? [])
    .filter(weapon => kind === 'All' || weapon.kind === kind)
    .filter(weapon => !query || weapon.name.toLowerCase().includes(query)), [weapons, kind, query])

  return <section className="page" aria-labelledby="finder-title">
    <div className="mark-head">
      <h1 id="finder-title" className="mark">Riven price lookup</h1>
      <p className="prose">Pick any weapon to see the cheapest rivens for it on warframe.market.</p>
    </div>
    {error && <p className="error-banner" role="alert">{error}</p>}
    <div className="af-controls">
      <div className="tally" role="group" aria-label="Weapon type">
        {KINDS.map(entry => <button type="button" key={entry} aria-pressed={kind === entry} onClick={() => setKind(entry)}>{entry}</button>)}
      </div>
      <label className="search-slot"><input type="search" value={search} onChange={event => setSearch(event.target.value)} placeholder="Search weapons" aria-label="Search weapons"/></label>
    </div>
    <div className="af-split">
      <ul className="af-grid">
        {list.slice(0, 120).map(weapon => <li key={weapon.path}>
          <button type="button" className={picked?.path === weapon.path ? 'af-card af-pick current' : 'af-card af-pick'} onClick={() => setPicked(weapon)} style={{ width: '100%' }}>
            {weapon.image && <img src={weapon.image} alt="" loading="lazy"/>}
            <h3>{weapon.name}</h3>
            <span className="af-sub">{weapon.kind}</span>
          </button>
        </li>)}
        {weapons && list.length === 0 && <li className="prose">No weapon matches.</li>}
      </ul>
      <aside className="af-side riven-market" aria-label="Listings">
        {!picked
          ? <p className="prose">Pick a weapon.</p>
          : <>
            <h2>{picked.name}</h2>
            {prices === undefined
              ? <p className="riven-market-note">Loading listings…</p>
              : prices === null
                ? <p className="riven-market-note">warframe.market does not list rivens for this weapon.</p>
                : 'error' in prices
                  ? <p className="riven-market-note">Could not load listings: {prices.error}</p>
                  : <>
                    <ListingTable title="Cheapest in game now" listings={prices.cheapest_ingame} empty="No seller in game is listing one."/>
                    <ListingTable title="Cheapest listed" listings={prices.cheapest} empty="Nothing listed."/>
                  </>}
          </>}
      </aside>
    </div>
  </section>
}
