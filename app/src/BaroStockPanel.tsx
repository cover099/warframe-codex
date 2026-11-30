import { useState } from 'react'
import type { WorldTrader } from './backend'

/** One offer in Baro's stock, with what the app knows about the account and the market. */
export interface BaroItem {
  item: string
  unique_name?: string | null
  ducats: number
  credits: number
  owned: number
  mastered: boolean
  masterable: boolean
  platinum: number | null
  plat_per_ducat: number | null
}

/** The trader as `get_world_timers` sends it; older builds send no stock at all. */
export interface BaroTrader extends WorldTrader {
  inventory?: BaroItem[]
  /** False before an inventory sync: ownership is then unknown, not zero. */
  holdings_known?: boolean
}

type Filter = 'all' | 'unmastered' | 'unowned'
type Sort = 'ratio' | 'unmastered' | 'ducats' | 'name'

const FILTERS: [Filter, string][] = [['all', 'All'], ['unmastered', 'Unmastered'], ['unowned', 'Unowned']]
const SORTS: [Sort, string][] = [['ratio', 'Best plat/ducat'], ['unmastered', 'Unmastered first'], ['ducats', 'Ducats'], ['name', 'Name']]

const unmastered = (offer: BaroItem) => offer.masterable && !offer.mastered
const byName = (a: BaroItem, b: BaroItem) => a.item.localeCompare(b.item)
/** Highest ratio first; an unpriced offer sorts after every priced one. */
const byRatio = (a: BaroItem, b: BaroItem) => (b.plat_per_ducat ?? -1) - (a.plat_per_ducat ?? -1) || byName(a, b)

const ORDER: Record<Sort, (a: BaroItem, b: BaroItem) => number> = {
  ratio: byRatio,
  unmastered: (a, b) => Number(unmastered(b)) - Number(unmastered(a)) || byRatio(a, b),
  ducats: (a, b) => b.ducats - a.ducats || byName(a, b),
  name: byName,
}

const credits = new Intl.NumberFormat('en', { notation: 'compact', maximumFractionDigits: 1 })

interface Props {
  trader: BaroTrader
  onClose: () => void
}

/** Baro's stock while he visits: cost, mastery, ownership and what each offer resells for. */
export default function BaroStockPanel({ trader, onClose }: Props) {
  const [filter, setFilter] = useState<Filter>('all')
  const [sort, setSort] = useState<Sort>('ratio')
  const [search, setSearch] = useState('')
  const stock = trader.inventory ?? []
  const known = trader.holdings_known ?? false
  const query = search.trim().toLowerCase()

  const shown = stock
    .filter(offer => filter === 'all'
      || (filter === 'unmastered' ? unmastered(offer) : known && offer.owned === 0))
    .filter(offer => !query || offer.item.toLowerCase().includes(query))
    .sort(ORDER[sort])

  return <section className="baro-stock" aria-label={`${trader.name} stock`}>
    <div className="baro-stock-head">
      <span><b>{trader.name}</b><small>{stock.length} items · {trader.location}</small></span>
      <button type="button" className="baro-close" onClick={onClose}>Close</button>
    </div>
    <div className="timers-tabs small" role="group" aria-label="Show">
      {FILTERS.map(([value, label]) => <button
        type="button" key={value} aria-pressed={filter === value} onClick={() => setFilter(value)}
        disabled={value === 'unowned' && !known}
        title={value === 'unowned' && !known ? 'Sync your inventory to see what you own' : undefined}>{label}</button>)}
    </div>
    <div className="baro-controls">
      <input type="search" placeholder="Search stock" aria-label="Search stock" value={search} onChange={event => setSearch(event.target.value)} />
      <select aria-label="Sort by" value={sort} onChange={event => setSort(event.target.value as Sort)}>
        {SORTS.map(([value, label]) => <option key={value} value={value}>{label}</option>)}
      </select>
    </div>
    <ul className="baro-list" aria-label="Stock">
      {shown.map(offer => <li key={offer.unique_name ?? offer.item}>
        <span className="baro-main">
          <b>{offer.item}</b>
          <small>{offer.ducats ? `${offer.ducats.toLocaleString('en')} ducats · ` : ''}{credits.format(offer.credits)} cr</small>
          {(offer.masterable || (known && offer.owned > 0)) && <span className="baro-badges">
            {offer.masterable && <em className={offer.mastered ? 'baro-badge mastered' : 'baro-badge unmastered'}>{offer.mastered ? 'Mastered' : 'Unmastered'}</em>}
            {known && offer.owned > 0 && <em className="baro-badge owned">Owned ×{offer.owned}</em>}
          </span>}
        </span>
        <span className="baro-value">
          <b>{offer.platinum != null ? `${offer.platinum}p` : '—'}</b>
          {offer.plat_per_ducat != null && <small>{(offer.plat_per_ducat * 100).toFixed(1)} p/100d</small>}
        </span>
      </li>)}
      {shown.length === 0 && <li className="timers-note">Nothing matches.</li>}
    </ul>
    <p className="timers-note">Prices from warframe.market's daily trades.</p>
  </section>
}
