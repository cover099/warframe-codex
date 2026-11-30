import { useEffect, useMemo, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { writeText } from '@tauri-apps/plugin-clipboard-manager'
import './prime-sets.css'

const IMAGE_BASE = 'https://raw.githubusercontent.com/WFCD/warframe-items/master/data/img/'

/** One tradable slot of a set: a blueprint or a part. */
export interface PrimeSetPart {
  name: string
  /** What warframe.market calls it: "Wisp Prime Chassis Blueprint". */
  market_name: string
  needed: number
  held: number
  missing: number
  platinum: number | null
}

export type PrimeSetStatus = 'complete' | 'one_part_away' | 'partial'

export interface PrimeSetEntry {
  path: string
  name: string
  /** "Wisp Prime Set". */
  market_set_name: string
  image_name: string | null
  tab: string
  owned: boolean
  mastered: boolean
  vaulted: boolean
  status: PrimeSetStatus
  complete_sets: number
  missing_parts: number
  held_parts: number
  set_platinum: number | null
  /** One set's parts sold separately; unpriced parts count as 0. */
  parts_platinum: number
  /** Every slot has a price, so `parts_platinum` is the full sum. */
  parts_priced: boolean
  set_bonus: number | null
  missing_cost: number | null
  parts: PrimeSetPart[]
}

export interface PrimeSetsSummary {
  complete_sets: number
  complete_platinum: number
  mastered_complete_sets: number
  mastered_complete_platinum: number
  one_part_away: number
}

export interface PrimeSetsView {
  catalog_ready: boolean
  holdings_known: boolean
  prices_ready: boolean
  summary: PrimeSetsSummary
  sets: PrimeSetEntry[]
}

export type PrimeSetFilter = 'ready' | 'one_away' | 'all'

export interface PrimeSetsPanelProps {
  onOpenFoundry?: (path: string, name: string) => void
  onSellSet?: (marketName: string, suggestedPrice: number | null) => void
  /** Where the sets come from; the backend command unless a test says otherwise. */
  loadSets?: () => Promise<PrimeSetsView>
}

const loadFromBackend = () => invoke<PrimeSetsView>('get_prime_sets')

/** What one complete set sells for: the set price, else its parts when every one is priced. */
function saleValue(set: PrimeSetEntry): number | null {
  return set.set_platinum ?? (set.parts_priced ? set.parts_platinum : null)
}

/** One set as trade chat reads it: `[Wisp Prime] Set 65p`, with a count past one. */
function wtsItem(set: PrimeSetEntry): string {
  const price = saleValue(set)
  const count = set.complete_sets > 1 ? ` x${set.complete_sets}` : ''
  return `[${set.name}] Set${count}${price === null ? '' : ` ${price}p`}`
}

/** A trade chat line selling every set given: `WTS [Wisp Prime] Set 65p | [Ash Prime] Set 90p`. */
function wtsLine(sets: PrimeSetEntry[]): string {
  return `WTS ${sets.map(wtsItem).join(' | ')}`
}

/** "+12p set bonus" when the set sells above its parts, "-4p vs parts" below them. */
function bonusLabel(set: PrimeSetEntry): string | null {
  if (set.set_bonus === null || !set.parts_priced) return null
  if (set.set_bonus > 0) return `+${set.set_bonus}p set bonus`
  if (set.set_bonus < 0) return `${set.set_bonus}p vs parts`
  return 'Same as parts'
}

function filterSets(sets: PrimeSetEntry[], filter: PrimeSetFilter, masteredOnly: boolean, query: string): PrimeSetEntry[] {
  const needle = query.trim().toLowerCase()
  return sets.filter(set =>
    (filter === 'all'
      || (filter === 'ready' && set.complete_sets >= 1)
      || (filter === 'one_away' && set.status === 'one_part_away'))
    && (!masteredOnly || set.mastered)
    && (!needle || set.name.toLowerCase().includes(needle)))
}

async function copyText(text: string) {
  try {
    await writeText(text)
  } catch (reason) {
    if (typeof navigator !== 'undefined' && navigator.clipboard) {
      await navigator.clipboard.writeText(text)
    } else {
      throw reason
    }
  }
}

const FILTERS: { key: PrimeSetFilter, label: string }[] = [
  { key: 'ready', label: 'Ready to sell' },
  { key: 'one_away', label: '1 part away' },
  { key: 'all', label: 'All held' },
]

export default function PrimeSetsPanel({ onOpenFoundry, onSellSet, loadSets = loadFromBackend }: PrimeSetsPanelProps = {}) {
  const [view, setView] = useState<PrimeSetsView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [filter, setFilter] = useState<PrimeSetFilter>('ready')
  const [masteredOnly, setMasteredOnly] = useState(false)
  const [query, setQuery] = useState('')
  const [open, setOpen] = useState<Set<string>>(() => new Set())
  const [selected, setSelected] = useState<Set<string>>(() => new Set())
  const [copied, setCopied] = useState<string | null>(null)
  const copiedTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)

  useEffect(() => {
    let live = true
    loadSets()
      .then(next => { if (live) setView(next) })
      .catch(reason => { if (live) setError(`Could not load Prime sets: ${String(reason)}`) })
    return () => { live = false }
  }, [loadSets])

  useEffect(() => () => clearTimeout(copiedTimer.current), [])

  const sets = useMemo(() => view?.sets ?? [], [view])
  const shown = useMemo(() => filterSets(sets, filter, masteredOnly, query), [sets, filter, masteredOnly, query])
  const counts = useMemo(() => ({
    ready: filterSets(sets, 'ready', masteredOnly, '').length,
    one_away: filterSets(sets, 'one_away', masteredOnly, '').length,
    all: filterSets(sets, 'all', masteredOnly, '').length,
  }), [sets, masteredOnly])
  // Selection only ever covers complete sets, in the order the list shows them.
  const chosen = useMemo(() => sets.filter(set => set.complete_sets >= 1 && selected.has(set.path)), [sets, selected])

  async function copy(key: string, text: string) {
    try {
      await copyText(text)
      setCopied(key)
      clearTimeout(copiedTimer.current)
      copiedTimer.current = setTimeout(() => setCopied(null), 2000)
    } catch (reason) {
      setError(`Could not copy: ${String(reason)}`)
    }
  }

  function toggle(setter: typeof setOpen, path: string) {
    setter(previous => {
      const next = new Set(previous)
      if (next.has(path)) next.delete(path)
      else next.add(path)
      return next
    })
  }

  const selectableShown = shown.filter(set => set.complete_sets >= 1)
  const allShownSelected = selectableShown.length > 0 && selectableShown.every(set => selected.has(set.path))

  function toggleAllShown() {
    setSelected(previous => {
      const next = new Set(previous)
      for (const set of selectableShown) {
        if (allShownSelected) next.delete(set.path)
        else next.add(set.path)
      }
      return next
    })
  }

  return <section className="prime-sets" aria-labelledby="prime-sets-title">
    <div className="prime-sets-head">
      <h2 id="prime-sets-title">Prime sets</h2>
      <p className="prose">Sets the parts you hold already complete, the ones a single part away, and what each fetches whole against its parts.</p>
    </div>

    {error && <p className="error-banner" role="alert">{error}</p>}

    {!view
      ? !error && <p className="prose">Loading Prime sets…</p>
      : !view.catalog_ready
        ? <p className="prose">The item catalogue has not downloaded yet.</p>
        : !view.holdings_known
          ? <p className="prose">Sync your inventory to see which Prime sets you hold.</p>
          : <>
            <dl className="prime-sets-summary" aria-label="Prime set summary">
              <div>
                <dt>Complete sets</dt>
                <dd>{view.summary.complete_sets}<small>{view.summary.complete_platinum}p</small></dd>
              </div>
              <div>
                <dt>Mastered &amp; complete</dt>
                <dd>{view.summary.mastered_complete_sets}<small>{view.summary.mastered_complete_platinum}p</small></dd>
              </div>
              <div>
                <dt>1 part away</dt>
                <dd>{view.summary.one_part_away}</dd>
              </div>
            </dl>
            {!view.prices_ready && <p className="prime-sets-note">Prices have not loaded yet: platinum figures read as unknown.</p>}

            <div className="prime-sets-controls">
              <label className="search-slot">
                <svg className="punch-glyph" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="square"><circle cx="10.5" cy="10.5" r="7"/><path d="M15.5 15.5 22 22"/></svg>
                <span className="sr-only">Search Prime sets</span>
                <input type="search" placeholder="Search Prime sets" value={query} onChange={event => setQuery(event.target.value)}/>
              </label>
              <div className="tally" role="group" aria-label="Show">
                {FILTERS.map(option => <button key={option.key} type="button" aria-pressed={filter === option.key} onClick={() => setFilter(option.key)}>
                  {option.label}<small>{counts[option.key]}</small>
                </button>)}
              </div>
              <div className="tally" role="group" aria-label="Mastery">
                <button type="button" aria-pressed={masteredOnly} onClick={() => setMasteredOnly(value => !value)}
                  title="Only sets of items you have already mastered, so selling them costs no mastery">Mastered only</button>
              </div>
            </div>

            <div className="prime-sets-bulk" role="region" aria-label="Bulk WTS">
              <label className="prime-sets-check">
                <input type="checkbox" checked={allShownSelected} disabled={selectableShown.length === 0} onChange={toggleAllShown}/>
                Select all shown complete sets
              </label>
              <span className="prime-sets-bulk-preview" aria-live="polite">
                {chosen.length > 0 ? wtsLine(chosen) : 'Tick complete sets to build one trade chat line.'}
              </span>
              <button type="button" className="prime-sets-action primary" disabled={chosen.length === 0}
                onClick={() => void copy('bulk', wtsLine(chosen))}>
                {copied === 'bulk' ? 'Copied!' : `Copy WTS (${chosen.length} ${chosen.length === 1 ? 'set' : 'sets'})`}
              </button>
              {chosen.length > 0 && <button type="button" className="prime-sets-action" onClick={() => setSelected(new Set())}>Clear</button>}
            </div>

            {shown.length === 0
              ? <p className="prime-sets-empty">{emptyMessage(filter, masteredOnly, query)}</p>
              : <ul className="prime-sets-list" aria-label="Prime sets">
                {shown.map(set => <SetCard
                  key={set.path}
                  set={set}
                  open={open.has(set.path)}
                  selected={selected.has(set.path)}
                  copied={copied === set.path}
                  onToggleOpen={() => toggle(setOpen, set.path)}
                  onToggleSelected={() => toggle(setSelected, set.path)}
                  onCopy={() => void copy(set.path, wtsLine([set]))}
                  onOpenFoundry={onOpenFoundry}
                  onSellSet={onSellSet}
                />)}
              </ul>}
          </>}
  </section>
}

function emptyMessage(filter: PrimeSetFilter, masteredOnly: boolean, query: string): string {
  if (query.trim()) return `No Prime set matches “${query.trim()}”.`
  const mastered = masteredOnly ? ' of a mastered item' : ''
  switch (filter) {
    case 'ready': return `No complete set${mastered} held.`
    case 'one_away': return `No set${mastered} is one part away.`
    case 'all': return `No Prime part${mastered} held.`
  }
}

interface SetCardProps {
  set: PrimeSetEntry
  open: boolean
  selected: boolean
  copied: boolean
  onToggleOpen: () => void
  onToggleSelected: () => void
  onCopy: () => void
  onOpenFoundry?: (path: string, name: string) => void
  onSellSet?: (marketName: string, suggestedPrice: number | null) => void
}

function SetCard({ set, open, selected, copied, onToggleOpen, onToggleSelected, onCopy, onOpenFoundry, onSellSet }: SetCardProps) {
  const [artFailed, setArtFailed] = useState(false)
  const complete = set.complete_sets >= 1
  const bonus = bonusLabel(set)
  const value = saleValue(set)
  const detailId = `prime-set-${set.path.replace(/[^A-Za-z0-9]/g, '-')}`

  return <li className={`prime-set ${set.status}`} aria-label={set.name}>
    <div className="prime-set-row">
      {complete
        ? <input type="checkbox" className="prime-set-select" checked={selected} onChange={onToggleSelected} aria-label={`Select ${set.name} for bulk WTS`}/>
        : <span className="prime-set-select" aria-hidden="true"/>}
      <span className="prime-set-art">
        {set.image_name && !artFailed
          ? <img src={IMAGE_BASE + set.image_name} alt="" loading="lazy" onError={() => setArtFailed(true)}/>
          : <span>{set.name.slice(0, 2)}</span>}
      </span>
      <button type="button" className="prime-set-summary" aria-expanded={open} aria-controls={detailId} onClick={onToggleOpen}>
        <span className="prime-set-name">{set.name}</span>
        <span className="prime-set-badges">
          {complete && <em className="badge sets">×{set.complete_sets} {set.complete_sets === 1 ? 'set' : 'sets'}</em>}
          {set.status === 'one_part_away' && <em className="badge away">1 part away</em>}
          {set.status === 'partial' && <em className="badge partial">{set.missing_parts} parts missing</em>}
          {set.vaulted && <em className="badge vaulted">Vaulted</em>}
          {set.mastered && <em className="badge mastered">Mastered</em>}
          {set.owned && <em className="badge owned">Owned</em>}
        </span>
      </button>
      <span className="prime-set-figures">
        <span className="prime-set-figure"><small>Set</small><b>{set.set_platinum === null ? '—' : `${set.set_platinum}p`}</b></span>
        <span className="prime-set-figure"><small>Parts</small><b>{set.parts_priced ? `${set.parts_platinum}p` : set.parts_platinum > 0 ? `≥${set.parts_platinum}p` : '—'}</b></span>
        {bonus && <span className={`prime-set-bonus ${(set.set_bonus ?? 0) > 0 ? 'up' : (set.set_bonus ?? 0) < 0 ? 'down' : ''}`}>{bonus}</span>}
      </span>
      <span className="prime-set-actions">
        {complete && <button type="button" className="prime-sets-action primary" onClick={onCopy} aria-label={`Copy WTS for ${set.name}`}>
          {copied ? 'Copied!' : 'Copy WTS'}
        </button>}
        {complete && onSellSet && <button type="button" className="prime-sets-action" onClick={() => onSellSet(set.market_set_name, value)}>Sell on market</button>}
        {onOpenFoundry && <button type="button" className="prime-sets-action" onClick={() => onOpenFoundry(set.path, set.name)}>Foundry</button>}
      </span>
    </div>
    {open && <div className="prime-set-detail" id={detailId}>
      <table>
        <thead><tr><th scope="col">Part</th><th scope="col">Held</th><th scope="col">Each</th></tr></thead>
        <tbody>
          {set.parts.map(part => <tr key={part.market_name} className={part.missing > 0 ? 'missing' : undefined}>
            <th scope="row" title={part.market_name}>{part.name}{part.needed > 1 && <small> ×{part.needed}</small>}</th>
            <td>{part.held}/{part.needed}{part.missing > 0 && <small> (need {part.missing})</small>}</td>
            <td>{part.platinum === null ? '—' : `${part.platinum}p`}</td>
          </tr>)}
        </tbody>
      </table>
      {!complete && <p className="prime-set-missing">
        {set.missing_cost === null ? 'Buy missing: no price for every missing part' : `Buy missing: ~${set.missing_cost}p`}
        {set.missing_cost !== null && set.set_platinum !== null && <> · set sells for {set.set_platinum}p</>}
      </p>}
    </div>}
  </li>
}
