import { useEffect, useMemo, useState } from 'react'
import { RivenPlanner } from './RivenPlanner'
import { formatStat, gradeClass, valueAt } from './rivenFormat'
import { getRivenPrices, getRivens, listRiven, rivenWatchState, setRivenWatch, type Riven, type RivenListing, type RivenPrices, type RivenStat, type RivensView } from './backend'

/** A weapon's listings: loaded, not on the market (`null`), failed, or not asked yet (absent). */
type PriceState = RivenPrices | null | { error: string }
type RollFilter = 'all' | 'unrolled' | 'rolled'
type SortKey = 'name' | 'plat' | 'rerolls'
const sortLabels: Record<SortKey, string> = { name: 'Name', plat: 'Plat', rerolls: 'Rerolls' }

/** The price a card is sorted by: the cheapest in-game seller, else the cheapest listing. */
function sortPrice(state: PriceState | undefined): number | null {
  if (!isPrices(state)) return null
  return state.cheapest_ingame[0]?.price ?? state.cheapest[0]?.price ?? null
}
const sleep = (ms: number) => new Promise(resolve => setTimeout(resolve, ms))
const isPrices = (state: PriceState | undefined): state is RivenPrices => !!state && 'cheapest' in state

const IMAGE_BASE = 'https://raw.githubusercontent.com/WFCD/warframe-items/master/data/img/'



/** Fuller is better: a positive's high roll, a negative's low one. */
function quality(stat: RivenStat) {
  const position = (stat.roll_percent + 10) / 20
  return Math.min(1, Math.max(0, stat.curse ? 1 - position : position))
}

/** The stat's worst and best values at `rank`. */
function range(stat: RivenStat, rank: number, max: number): [number, number] {
  const centre = valueAt(stat.max_rank_value, rank, max) / (1 + stat.roll_percent / 100)
  return stat.curse ? [centre * 1.1, centre * 0.9] : [centre * 0.9, centre * 1.1]
}


function syncedLabel(unix: number) {
  return new Date(unix * 1000).toLocaleString()
}

export default function RivensPage() {
  const [data, setData] = useState<RivensView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [search, setSearch] = useState('')
  const [selected, setSelected] = useState<string | null>(null)
  const [prices, setPrices] = useState<Record<string, PriceState>>({})
  const [rollFilter, setRollFilter] = useState<RollFilter>('all')
  const [watching, setWatching] = useState(false)
  const [watchProblem, setWatchProblem] = useState<string | null>(null)
  // While watching, check every few seconds whether the screen can be read at all.
  useEffect(() => {
    let active = true
    const check = () => { void rivenWatchState().then(state => { if (active) { setWatching(state.watching); setWatchProblem(state.problem) } }).catch(() => {}) }
    check()
    const timer = setInterval(check, 4000)
    return () => { active = false; clearInterval(timer) }
  }, [])
  const toggleWatch = () => { void setRivenWatch(!watching).then(setWatching).catch(() => {}) }
  const [sort, setSort] = useState<{ key: SortKey; descending: boolean }>({ key: 'name', descending: false })
  // A new key starts at its useful end (most plat, most rolls first); the same key again flips it.
  const chooseSort = (key: SortKey) => setSort(current => current.key === key
    ? { key, descending: !current.descending }
    : { key, descending: key !== 'name' })

  useEffect(() => {
    let active = true
    getRivens()
      .then(next => { if (active) setData(next) })
      .catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [])

  // Cards fill in the background, one weapon at a time and spaced out by the backend, which also
  // answers from its disk cache when it can. A refusal means the market is cooling down, so the
  // loop waits that out rather than asking again.
  useEffect(() => {
    if (!data?.rivens.length) return
    let active = true
    const paths = [...new Set(data.rivens.map(riven => riven.weapon_path))]
    void (async () => {
      for (const path of paths) {
        for (let attempt = 0; active; attempt++) {
          try {
            const result = await getRivenPrices(path)
            if (active) setPrices(current => ({ ...current, [path]: current[path] && isPrices(current[path]) ? current[path] : result }))
            break
          } catch (reason) {
            const message = String(reason)
            if (/rate limit/i.test(message) && attempt < 3) {
              await sleep(125_000)
              continue
            }
            if (active) setPrices(current => ({ ...current, [path]: current[path] ?? { error: message } }))
            break
          }
        }
        if (!active) return
      }
    })()
    return () => { active = false }
  }, [data])

  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase()
    return (data?.rivens ?? [])
      .filter(riven => rollFilter === 'all' || (rollFilter === 'unrolled') === (riven.rerolls === 0))
      .filter(riven => !needle || riven.weapon.toLowerCase().includes(needle) || riven.name.toLowerCase().includes(needle))
      .sort((a, b) => {
        const byName = a.weapon.localeCompare(b.weapon) || a.name.localeCompare(b.name)
        const direction = sort.descending ? -1 : 1
        if (sort.key === 'name') return direction * byName
        if (sort.key === 'rerolls') return direction * (a.rerolls - b.rerolls) || byName
        // Rivens not priced yet go last whichever way the sort runs.
        const pa = sortPrice(prices[a.weapon_path])
        const pb = sortPrice(prices[b.weapon_path])
        if (pa === null || pb === null) return pa === pb ? byName : pa === null ? 1 : -1
        return direction * (pa - pb) || byName
      })
  }, [data, search, rollFilter, sort, prices])

  const chosen = data?.rivens.find(riven => riven.id === selected) ?? null
  const chosenPath = chosen?.weapon_path ?? null

  // An opened riven is priced at once and fresher, not in its turn.
  useEffect(() => {
    if (!chosenPath) return
    let active = true
    getRivenPrices(chosenPath, true)
      .then(result => { if (active) setPrices(current => ({ ...current, [chosenPath]: result })) })
      .catch(reason => { if (active) setPrices(current => ({ ...current, [chosenPath]: isPrices(current[chosenPath]) ? current[chosenPath] : { error: String(reason) } })) })
    return () => { active = false }
  }, [chosenPath])
  const unrolledCount = data?.rivens.filter(riven => riven.rerolls === 0).length ?? 0
  const rollTabs: Array<[RollFilter, string, number]> = [
    ['all', 'All', data?.rivens.length ?? 0],
    ['unrolled', 'Unrolled', unrolledCount],
    ['rolled', 'Rolled', (data?.rivens.length ?? 0) - unrolledCount],
  ]

  return <section className="page" aria-labelledby="rivens-title">
    <div className="mark-head">
      <h1 id="rivens-title" className="mark">Rivens</h1>
      <p className="prose">Every unveiled riven from the last inventory read, with each stat graded by where its roll landed in its range.</p>
    </div>

    <div className="riven-watch">
      <button type="button" className="stamp" aria-pressed={watching} onClick={toggleWatch}>{watching ? 'Stop watching rivens' : 'Watch rerolls & chat rivens'}</button>
      <p className="book-note">{watching
        ? 'Reading the screen every couple of seconds. Open a riven\'s Cycle screen in game and the overlay shows each stat\'s roll for both versions.'
        : 'Over the game: the roll % of every stat while you cycle a riven, and the grades of a riven you open from a chat link. Reads screen pixels only.'}</p>
      {watching && watchProblem && <p className="riven-sell-error">{watchProblem}</p>}
    </div>

    {error && <p className="error-banner" role="alert">{error}</p>}

    {!data
      ? !error && <p className="prose">Loading rivens…</p>
      : data.synced_unix === null
        ? <Empty title="No rivens read yet" detail="Refresh the inventory once under Full access with Warframe running. Rivens are read on every sync after that."/>
        : !data.catalog_ready
          ? <Empty title="The item catalog is not downloaded yet" detail="Riven stats are read through the WFCD catalog. Refresh the inventory once while online."/>
          : <div className="register">
            <div className="register-controls">
              <label className="search-slot">
                <svg className="punch-glyph" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="square"><circle cx="10.5" cy="10.5" r="7"/><path d="M15.5 15.5 22 22"/></svg>
                <span className="sr-only">Search rivens</span>
                <input type="search" aria-label="Search rivens" placeholder="Search by weapon…" value={search} onChange={event => setSearch(event.target.value)}/>
              </label>
              <div className="tally" role="group" aria-label="Rerolls">
                {rollTabs.map(([value, label, count]) => <button
                  type="button"
                  key={value}
                  aria-pressed={rollFilter === value}
                  onClick={() => setRollFilter(value)}
                >{label} <small>{count}</small></button>)}
              </div>
              <div className="sort-slot" role="group" aria-label="Sort rivens">
                <span>Sort</span>
                <div className="tally">
                  {(Object.keys(sortLabels) as SortKey[]).map(key => <button
                    type="button"
                    key={key}
                    aria-pressed={sort.key === key}
                    onClick={() => chooseSort(key)}
                  >{sortLabels[key]}{sort.key === key && <small aria-label={sort.descending ? 'descending' : 'ascending'}>{sort.descending ? '↓' : '↑'}</small>}</button>)}
                </div>
              </div>
            </div>
            <div className="register-bar">
              <span className="register-line">
                {filtered.length} of {data.rivens.length} rivens · read {syncedLabel(data.synced_unix)}
                {data.unreadable ? ` · ${data.unreadable} not readable` : ''}
              </span>
            </div>

            <div className={chosen ? 'riven-layout open' : 'riven-layout'}>
              {filtered.length
                ? <ul className="riven-grid" aria-label="Rivens">
                  {filtered.map(riven => <li key={riven.id}>
                    <RivenCard riven={riven} prices={prices[riven.weapon_path]} active={riven.id === selected} onSelect={() => setSelected(current => current === riven.id ? null : riven.id)}/>
                  </li>)}
                </ul>
                : <Empty title="No rivens match" detail={data.rivens.length ? 'Try another weapon name or tab.' : 'This account holds no unveiled rivens.'}/>}
              {chosen && <RivenDetail key={chosen.id} riven={chosen} prices={prices[chosen.weapon_path]} onClose={() => setSelected(null)}/>}
            </div>
          </div>}
  </section>
}

function RivenCard({ riven, prices, active, onSelect }: { riven: Riven; prices: PriceState | undefined; active: boolean; onSelect: () => void }) {
  return <button type="button" className={active ? 'riven-card active' : 'riven-card'} aria-pressed={active} onClick={onSelect}>
    <span className="riven-title"><b>{riven.weapon}</b> {riven.name}</span>
    <span className="riven-stats">
      {riven.stats.map(stat => <span key={stat.tag + String(stat.curse)} className={stat.curse ? 'riven-stat curse' : 'riven-stat'}>
        <span className={`riven-grade ${gradeClass(stat.grade)}`}>{stat.grade}</span>
        {formatStat(stat, valueAt(stat.max_rank_value, riven.rank, riven.max_rank))} {stat.label}
      </span>)}
    </span>
    <span className="riven-foot">
      <span>Rank {riven.rank}/{riven.max_rank}</span>
      <span className={riven.rerolls === 0 ? 'riven-unrolled' : undefined}>{riven.rerolls === 0 ? 'Unrolled' : `${riven.rerolls} ${riven.rerolls === 1 ? 'roll' : 'rolls'}`}</span>
    </span>
    <span className="riven-price-line">{priceSummary(prices)}</span>
  </button>
}

function RivenDetail({ riven, prices, onClose }: { riven: Riven; prices: PriceState | undefined; onClose: () => void }) {
  const [rank, setRank] = useState(riven.rank)
  const [artFailed, setArtFailed] = useState(false)
  return <aside className="riven-detail" aria-label={`${riven.weapon} ${riven.name}`}>
    <div className="riven-detail-head">
      {riven.weapon_image && !artFailed && <img src={IMAGE_BASE + riven.weapon_image} alt="" onError={() => setArtFailed(true)}/>}
      <div>
        <h2><span>{riven.weapon}</span> {riven.name}</h2>
        <dl className="riven-facts">
          <div><dt>Rank</dt><dd>{riven.rank}/{riven.max_rank}</dd></div>
          <div><dt>Rerolls</dt><dd>{riven.rerolls}</dd></div>
          <div><dt>Drain</dt><dd>{riven.drain}{riven.polarity ? ` ${riven.polarity}` : ''}</dd></div>
          <div><dt>Min. MR</dt><dd>{riven.mastery_req}</dd></div>
        </dl>
      </div>
      <button type="button" className="riven-close" aria-label="Close riven details" onClick={onClose}>×</button>
    </div>

    <div className="riven-level">
      <span>Values at rank</span>
      <div className="tally" role="group" aria-label="Rank">
        {Array.from({ length: riven.max_rank + 1 }, (_, value) => <button
          type="button"
          key={value}
          aria-pressed={rank === value}
          onClick={() => setRank(value)}
        >{value}</button>)}
      </div>
    </div>

    <ul className="riven-rolls">
      {riven.stats.map(stat => {
        const [worst, best] = range(stat, rank, riven.max_rank)
        return <li key={stat.tag + String(stat.curse)} className={stat.curse ? 'curse' : undefined}>
          <span className="riven-roll-name">{formatStat(stat, valueAt(stat.max_rank_value, rank, riven.max_rank))} {stat.label}</span>
          <span className={`riven-grade ${gradeClass(stat.grade)}`}>{stat.grade}</span>
          <span className="riven-bar-end lo">{formatStat(stat, worst)}</span>
          <span className="riven-bar" title={`${stat.roll_percent >= 0 ? '+' : ''}${stat.roll_percent.toFixed(1)}% roll`}>
            <span className={gradeClass(stat.grade)} style={{ width: `${quality(stat) * 100}%` }}/>
          </span>
          <span className="riven-bar-end hi">{formatStat(stat, best)}</span>
        </li>
      })}
    </ul>

    <RivenPlanner riven={riven}/>

    <SellPanel riven={riven} prices={prices}/>

    <section className="riven-market" aria-label="warframe.market listings">
      <h3>On warframe.market</h3>
      {prices === undefined
        ? <p className="riven-market-note">Loading listings…</p>
        : prices === null
          ? <p className="riven-market-note">warframe.market does not list rivens for this weapon.</p>
          : !isPrices(prices)
            ? <p className="riven-market-note">Could not load listings: {prices.error}</p>
            : <>
              <ListingTable title="Cheapest in game now" listings={prices.cheapest_ingame} empty="No seller in game is listing one in the cheapest 100."/>
              <ListingTable title="Cheapest listed" listings={prices.cheapest} empty="Nothing listed."/>
              <p className="riven-market-note">Any rolls, from the cheapest {prices.listed} open listings.</p>
            </>}
    </section>
  </aside>
}

/** List this riven, exactly as read, at one price. Starts at the cheapest in-game price. */
function SellPanel({ riven, prices }: { riven: Riven; prices: PriceState | undefined }) {
  const suggested = isPrices(prices) ? prices.cheapest_ingame[0]?.price ?? 0 : 0
  const [price, setPrice] = useState(suggested)
  const [edited, setEdited] = useState(false)
  const [busy, setBusy] = useState(false)
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null)
  // Follow the suggestion as listings arrive, until the player types their own.
  useEffect(() => { if (!edited) setPrice(suggested) }, [suggested, edited])

  async function submit() {
    setBusy(true)
    setNote(null)
    try {
      await listRiven(riven.id, price)
      setNote({ ok: true, text: `Listed for ${price}p on warframe.market.` })
    } catch (reason) {
      setNote({ ok: false, text: String(reason) })
    } finally {
      setBusy(false)
    }
  }

  return <section className="riven-sell" aria-label="Sell this riven">
    <h3>Sell on warframe.market</h3>
    <form onSubmit={event => { event.preventDefault(); void submit() }}>
      <label>
        <span>Price</span>
        <input
          type="number"
          min={1}
          max={900000}
          inputMode="numeric"
          value={price}
          onChange={event => { setEdited(true); setPrice(Math.max(0, Math.floor(Number(event.target.value) || 0))) }}
        />
        <span aria-hidden="true">p</span>
      </label>
      <button type="submit" className="stamp" disabled={busy || price < 1}>{busy ? 'Listing…' : 'List riven'}</button>
    </form>
    <p className="riven-market-note">
      {edited ? 'Your price.' : suggested ? 'Cheapest in-game price for this weapon.' : 'No in-game price yet: set one.'} Lists this exact riven, its stats at rank {riven.rank}, as a fixed-price sale.
    </p>
    {note && <p className={note.ok ? 'riven-sell-ok' : 'riven-sell-error'} role="status">{note.text}</p>}
  </section>
}

function priceSummary(prices: PriceState | undefined) {
  if (prices === undefined) return 'Prices loading…'
  if (prices === null) return 'Not on warframe.market'
  if (!isPrices(prices)) return 'Prices unavailable'
  const low = prices.cheapest[0]
  const ingame = prices.cheapest_ingame[0]
  if (!low) return 'None listed'
  return <>From <b>{low.price}p</b>{ingame ? <> · in game <b>{ingame.price}p</b></> : ' · none in game'}</>
}

function listingStat(stat: { name: string; value: number; positive: boolean }) {
  // The market sends faction damage as the multiplier itself (1.06), everything else in its unit.
  if (stat.name.startsWith('Damage to ')) return `x${stat.value.toFixed(2)} ${stat.name}`
  const unit = stat.name === 'Punch Through' ? '' : '%'
  return `${stat.value > 0 ? '+' : ''}${stat.value}${unit} ${stat.name}`
}

export function ListingTable({ title, listings, empty }: { title: string; listings: RivenListing[]; empty: string }) {
  return <div className="riven-listings">
    <h4>{title}</h4>
    {listings.length
      ? <ul>
        {listings.map(listing => <li key={listing.id}>
          <span className="riven-listing-price">{listing.price}p{listing.auction && <small> bid</small>}</span>
          <span className="riven-listing-body">
            <span className="riven-listing-name">{listing.name}</span>
            <span className="riven-listing-stats">{listing.stats.map(stat => <span key={stat.name} className={stat.positive ? undefined : 'curse'}>{listingStat(stat)}</span>)}</span>
          </span>
          <span className="riven-listing-seller">
            <span className={`seller-dot ${listing.status}`} title={listing.status}/>
            {listing.seller}
            <small>{listing.rerolls ?? 0} rolls · MR {listing.mastery_req ?? '?'}</small>
          </span>
        </li>)}
      </ul>
      : <p className="riven-market-note">{empty}</p>}
  </div>
}

function Empty({ title, detail }: { title: string; detail: string }) {
  return <div className="empty-state">
    <span className="void-mark" aria-hidden="true"/>
    <h2>{title}</h2>
    <p>{detail}</p>
  </div>
}
