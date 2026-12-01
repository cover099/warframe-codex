import { useEffect, useMemo, useState } from 'react'
import { getModPlanner, type AppView, type ModInfo, type ModPlannerView } from './backend'
import { WikiGuide } from './FoundryPage'

type Scope = 'all' | 'mods' | 'arcanes'
type Filter = 'all' | 'ready' | 'notmaxed' | 'owned' | 'missing'
type SortKey = 'default' | 'r0-desc' | 'max-desc' | 'finish-asc'
const PAGE = 96
const PLAN_KEY = 'tennoscope.modPlan'

/** Endo to go from `rank` to `max`: 10/20/30/40 by rarity, doubling each rank. */
function endoToMax(rarity: string, rank: number, max: number) {
  const base = rarity === 'Common' ? 10 : rarity === 'Uncommon' ? 20 : rarity === 'Legendary' ? 40 : 30
  let total = 0
  for (let r = rank; r < max; r++) total += base * 2 ** r
  return total
}
const creditsFor = (endo: number) => Math.floor(endo * 483 / 10)

/** Rank-0 arcane copies represented by one copy at `rank`: 1, 3, 6, 10, 15, 21. */
function arcaneCopiesForRank(rank: number) {
  const clamped = Math.max(0, Math.floor(rank))
  return (clamped + 1) * (clamped + 2) / 2
}

function readPlan(): string[] {
  try { return JSON.parse(localStorage.getItem(PLAN_KEY) ?? '[]') as string[] } catch { return [] }
}
function writePlan(plan: string[]) {
  try { localStorage.setItem(PLAN_KEY, JSON.stringify(plan)) } catch { /* the plan just isn't remembered */ }
}

interface Row {
  mod: ModInfo
  arcane: boolean
  copies: number
  rank: number
  /** For mods: Endo/credits to max from best rank. For arcanes: always 0. */
  endo: number
  credits: number
  /** For arcanes: R0-equivalent copies held across all ranks, total needed for max rank, and shortfall. */
  equivHeld: number
  maxCopies: number
  copiesNeeded: number
  /** Market pricing from daily dump (R0 unit price and max-rank price). */
  r0Plat: number | null
  maxPlat: number | null
  /** For arcanes with a known R0 price: estimated plat to buy the missing R0 copies. */
  platToFinish: number | null
}

/** Mods & Arcanes Planner: every rankable mod and arcane, what you hold, and what maxing it takes. */
export default function ModPlannerPage({ view, initialSearch = '' }: { view: AppView; initialSearch?: string }) {
  const [data, setData] = useState<ModPlannerView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [scope, setScope] = useState<Scope>('all')
  const [filter, setFilter] = useState<Filter>('all')
  const [sort, setSort] = useState<SortKey>('default')
  const [kind, setKind] = useState('All')
  const [search, setSearch] = useState(initialSearch)
  const [shown, setShown] = useState(PAGE)
  const [plan, setPlan] = useState<string[]>(readPlan)
  const [selected, setSelected] = useState<string | null>(null)

  useEffect(() => {
    if (initialSearch) {
      setSearch(initialSearch)
      setScope('all')
      setFilter('all')
      setKind('All')
      setShown(PAGE)
    }
  }, [initialSearch])

  useEffect(() => {
    let active = true
    Promise.resolve().then(getModPlanner).then(next => { if (active) setData(next) }).catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [])

  // Copies held, best rank, and (for arcanes) total R0-equivalent copies across all owned stacks.
  const held = useMemo(() => {
    const map = new Map<string, { copies: number; rank: number; equiv: number }>()
    for (const item of view.collection.items) {
      if (item.category !== 'mod' && item.category !== 'arcane') continue
      const path = item.id.split('#')[0]
      const row = map.get(path) ?? { copies: 0, rank: 0, equiv: 0 }
      const itemRank = item.rank ?? 0
      row.copies += item.quantity
      row.rank = Math.max(row.rank, itemRank)
      row.equiv += item.quantity * arcaneCopiesForRank(itemRank)
      map.set(path, row)
    }
    return map
  }, [view.collection.items])

  // The catalogue lists some mods twice under one name (old and PvP copies). Show one card per
  // (category, name), counting copies of every variant, ranked by the variant you hold most of.
  const rows: Row[] = useMemo(() => {
    const byKey = new Map<string, Row>()
    for (const mod of data?.mods ?? []) {
      const arcane = Boolean(mod.arcane)
      const own = held.get(mod.unique_name)
      const copies = own?.copies ?? 0
      const rank = Math.min(own?.rank ?? 0, mod.max_rank)
      const equivHeld = own?.equiv ?? 0
      const r0Plat = mod.r0_platinum ?? null
      const maxPlat = mod.max_platinum ?? null
      const key = `${arcane ? 'a' : 'm'}:${mod.name}`
      const seen = byKey.get(key)
      if (!seen) {
        byKey.set(key, { mod, arcane, copies, rank, endo: 0, credits: 0, equivHeld, maxCopies: 0, copiesNeeded: 0, r0Plat, maxPlat, platToFinish: null })
        continue
      }
      const total = seen.copies + copies
      const totalEquiv = seen.equivHeld + equivHeld
      const bestR0 = seen.r0Plat ?? r0Plat
      const bestMax = seen.maxPlat ?? maxPlat
      // Keep the variant you actually hold, at its best rank.
      if (copies > 0 && (seen.copies === 0 || rank > seen.rank)) {
        byKey.set(key, { mod, arcane, copies: total, rank, endo: 0, credits: 0, equivHeld: totalEquiv, maxCopies: 0, copiesNeeded: 0, r0Plat: bestR0, maxPlat: bestMax, platToFinish: null })
      } else {
        seen.copies = total
        seen.equivHeld = totalEquiv
        seen.r0Plat = bestR0
        seen.maxPlat = bestMax
      }
    }
    return [...byKey.values()].map(row => {
      if (row.arcane) {
        const maxCopies = arcaneCopiesForRank(row.mod.max_rank)
        const copiesNeeded = row.copies > 0 && row.rank >= row.mod.max_rank
          ? 0
          : Math.max(0, maxCopies - row.equivHeld)
        const platToFinish = copiesNeeded > 0 && row.r0Plat !== null ? copiesNeeded * row.r0Plat : null
        return { ...row, endo: 0, credits: 0, maxCopies, copiesNeeded, platToFinish }
      }
      const endo = endoToMax(row.mod.rarity, row.rank, row.mod.max_rank)
      return { ...row, endo, credits: creditsFor(endo) }
    })
  }, [data, held])

  const endo = data?.endo ?? null
  const credits = data?.credits ?? null
  const isReadyToFuse = (row: Row) => row.arcane
    ? row.copies > 0 && row.rank < row.mod.max_rank && row.copiesNeeded === 0
    : row.copies > 0 && row.rank < row.mod.max_rank && row.endo > 0 && endo !== null && row.endo <= endo

  const modRows = useMemo(() => rows.filter(row => !row.arcane), [rows])
  const arcaneRows = useMemo(() => rows.filter(row => row.arcane), [rows])
  const scoped = scope === 'mods' ? modRows : scope === 'arcanes' ? arcaneRows : rows

  const kinds = useMemo(() => ['All', ...[...new Set(scoped.map(row => row.mod.kind))].sort()], [scoped])
  const effectiveKind = kinds.includes(kind) ? kind : 'All'
  const query = search.trim().toLowerCase()
  const filtered = scoped
    .filter(row => effectiveKind === 'All' || row.mod.kind === effectiveKind)
    .filter(row => !query || row.mod.name.toLowerCase().includes(query))
    .filter(row => {
      if (filter === 'all') return true
      if (filter === 'ready') return isReadyToFuse(row)
      if (filter === 'missing') return row.copies === 0
      if (filter === 'owned') return row.copies > 0 && row.rank < row.mod.max_rank
      return row.rank < row.mod.max_rank
    })

  const visible = useMemo(() => {
    if (sort === 'default') return filtered
    const copy = [...filtered]
    if (sort === 'r0-desc') {
      copy.sort((a, b) => (b.r0Plat ?? -1) - (a.r0Plat ?? -1) || a.mod.name.localeCompare(b.mod.name))
    } else if (sort === 'max-desc') {
      copy.sort((a, b) => (b.maxPlat ?? b.r0Plat ?? -1) - (a.maxPlat ?? a.r0Plat ?? -1) || a.mod.name.localeCompare(b.mod.name))
    } else if (sort === 'finish-asc') {
      copy.sort((a, b) => (a.platToFinish ?? Number.POSITIVE_INFINITY) - (b.platToFinish ?? Number.POSITIVE_INFINITY) || a.mod.name.localeCompare(b.mod.name))
    }
    return copy
  }, [filtered, sort])

  const ownedMods = modRows.filter(row => row.copies > 0)
  const maxedMods = ownedMods.filter(row => row.rank >= row.mod.max_rank).length
  const ownedArcanes = arcaneRows.filter(row => row.copies > 0)
  const maxedArcanes = ownedArcanes.filter(row => row.rank >= row.mod.max_rank).length
  const readyArcanesCount = arcaneRows.filter(row => row.copies > 0 && row.rank < row.mod.max_rank && row.copiesNeeded === 0).length

  const planned = rows.filter(row => plan.includes(row.mod.unique_name))
  const planEndo = planned.reduce((sum, row) => sum + (!row.arcane && row.copies > 0 ? row.endo : 0), 0)
  const planCredits = creditsFor(planEndo)
  const planArcaneCopies = planned.reduce((sum, row) => sum + (row.arcane ? row.copiesNeeded : 0), 0)
  const planArcanePlat = planned.reduce((sum, row) => sum + (row.platToFinish ?? 0), 0)
  const chosen = useMemo(() => rows.find(row => row.mod.unique_name === selected) ?? null, [rows, selected])

  const readyCount = planned.filter(isReadyToFuse).length

  function toggle(path: string) {
    const next = plan.includes(path) ? plan.filter(entry => entry !== path) : [...plan, path]
    setPlan(next)
    writePlan(next)
  }

  const scopeLabel = scope === 'arcanes' ? 'arcanes' : scope === 'mods' ? 'mods' : 'mods & arcanes'

  return <section className="page" aria-labelledby="modplanner-title">
    <div className="mark-head"><h1 id="modplanner-title" className="mark">Mods &amp; Arcanes</h1></div>
    {error && <p className="error-banner" role="alert">{error}</p>}
    <div className="af-tiles">
      <div className="af-tile"><small>Mods at max rank</small><b>{maxedMods.toLocaleString()}<small>/ {modRows.length.toLocaleString()}</small></b>
        <div className="af-bar"><span style={{ width: `${modRows.length ? maxedMods / modRows.length * 100 : 0}%` }}/></div><small>{ownedMods.length} owned types</small></div>
      <div className="af-tile"><small>Arcanes at max rank</small><b>{maxedArcanes.toLocaleString()}<small>/ {arcaneRows.length.toLocaleString()}</small></b>
        <div className="af-bar"><span style={{ width: `${arcaneRows.length ? maxedArcanes / arcaneRows.length * 100 : 0}%` }}/></div>
        <small>
          {ownedArcanes.length} owned
          {readyArcanesCount > 0 ? ` · ${readyArcanesCount} ready to fuse` : ''}
          {planArcaneCopies > 0 ? ` · ${planArcaneCopies.toLocaleString()} R0 needed${planArcanePlat > 0 ? ` (~${planArcanePlat.toLocaleString()}p)` : ''}` : ''}
        </small></div>
      <div className="af-tile"><small>Endo owned / needed for plan</small><b>{endo === null ? '–' : endo.toLocaleString()}<small>/ {planEndo.toLocaleString()}</small></b>
        <small>{endo === null ? 'Sync your inventory to see Endo' : endo >= planEndo ? `${(endo - planEndo).toLocaleString()} extra to spare` : `${(planEndo - endo).toLocaleString()} short`}</small></div>
      <div className="af-tile"><small>Credits owned / needed for plan</small><b>{credits === null ? '–' : credits.toLocaleString()}<small>/ {planCredits.toLocaleString()}</small></b>
        <small>{credits === null ? 'Sync your inventory to see credits' : credits >= planCredits ? `${(credits - planCredits).toLocaleString()} extra to spare` : `${(planCredits - credits).toLocaleString()} short`}</small></div>
    </div>
    <div className="af-split">
      <div className="page">
        <div className="tally" role="group" aria-label="Category">
          {([['all', `All (${rows.length})`], ['mods', `Mods (${modRows.length})`], ['arcanes', `Arcanes (${arcaneRows.length})`]] as const).map(([value, label]) =>
            <button type="button" key={value} aria-pressed={scope === value} onClick={() => { setScope(value); setKind('All'); setShown(PAGE) }}>{label}</button>)}
        </div>
        <div className="af-controls">
          <label className="search-slot"><input type="search" value={search} onChange={event => { setSearch(event.target.value); setShown(PAGE) }} placeholder="Search mods and arcanes" aria-label="Search mods and arcanes"/></label>
          <select value={effectiveKind} onChange={event => { setKind(event.target.value); setShown(PAGE) }} aria-label="Upgrade type">
            {kinds.map(entry => <option key={entry} value={entry}>{entry === 'All' ? 'All types' : entry}</option>)}
          </select>
          <select value={sort} onChange={event => { setSort(event.target.value as SortKey); setShown(PAGE) }} aria-label="Sort upgrades">
            <option value="default">Sort: A–Z</option>
            <option value="max-desc">Max rank plat ↓</option>
            <option value="r0-desc">R0 plat ↓</option>
            <option value="finish-asc">Cheapest to finish ↑</option>
          </select>
        </div>
        <div className="tally" role="group" aria-label="Show">
          {([['all', 'All'], ['ready', 'Ready to fuse'], ['notmaxed', 'Not maxed'], ['owned', 'Owned, not maxed'], ['missing', 'Not owned']] as const).map(([value, label]) =>
            <button type="button" key={value} aria-pressed={filter === value} onClick={() => { setFilter(value); setShown(PAGE) }}>{label}</button>)}
        </div>
        <p className="register-line">{data ? `${visible.length.toLocaleString()} ${scopeLabel}` : 'Loading mods & arcanes…'}</p>
        <ul className="af-grid">
          {visible.slice(0, shown).map(row => {
            const pct = row.arcane
              ? (row.copies > 0 && row.rank >= row.mod.max_rank ? 100 : row.maxCopies > 0 ? Math.min(100, row.equivHeld / row.maxCopies * 100) : 0)
              : (row.copies === 0 ? 0 : row.mod.max_rank > 0 ? row.rank / row.mod.max_rank * 100 : 100)
            return <li key={row.mod.unique_name} className={selected === row.mod.unique_name ? 'af-card mod-card current' : 'af-card mod-card'}>
              <button type="button" className="af-star" aria-pressed={plan.includes(row.mod.unique_name)} aria-label={`Plan ${row.mod.name}`} onClick={() => toggle(row.mod.unique_name)}>{plan.includes(row.mod.unique_name) ? '★' : '☆'}</button>
              <button type="button" className="mod-card-body" aria-pressed={selected === row.mod.unique_name} onClick={() => setSelected(current => current === row.mod.unique_name ? null : row.mod.unique_name)}>
                {row.mod.image && <img src={row.mod.image} alt="" loading="lazy"/>}
                <h3>{row.mod.name}</h3>
                <span className="af-sub">{row.mod.kind}, {row.mod.rarity}</span>
                {row.copies > 0
                  ? <span className="af-tag good">✓ Owned, {row.copies} {row.copies === 1 ? 'copy' : 'copies'}</span>
                  : <span className="af-tag warn">Not owned</span>}
                <div className="af-rows">
                  <span>{row.copies > 0 ? `Rank ${row.rank} / ${row.mod.max_rank}` : `Max rank ${row.mod.max_rank}`}</span>
                  <div className="af-bar"><span style={{ width: `${pct}%` }}/></div>
                  {row.arcane
                    ? <>
                      <span>{row.copies > 0 && row.rank >= row.mod.max_rank
                        ? 'Max rank owned'
                        : row.copiesNeeded === 0
                          ? 'Ready to fuse to max'
                          : `${row.copiesNeeded} more R0 ${row.copiesNeeded === 1 ? 'copy' : 'copies'} to max`}</span>
                      <span>{Math.min(row.equivHeld, row.maxCopies)} / {row.maxCopies} R0 copies</span>
                      {(row.r0Plat !== null || row.maxPlat !== null) && <span>
                        {row.r0Plat !== null ? `R0 ${row.r0Plat.toLocaleString()}p` : ''}
                        {row.r0Plat !== null && row.maxPlat !== null ? ' · ' : ''}
                        {row.maxPlat !== null ? `Max ${row.maxPlat.toLocaleString()}p` : ''}
                      </span>}
                      {row.platToFinish !== null && <span>Est. ~{row.platToFinish.toLocaleString()}p to finish</span>}
                    </>
                    : <>
                      <span>{row.endo === 0 && row.copies > 0 ? 'Max rank owned' : `${row.endo.toLocaleString()} Endo to max`}</span>
                      <span>{row.credits.toLocaleString()} credits to max</span>
                      {(row.r0Plat !== null || row.maxPlat !== null) && <span>
                        {row.r0Plat !== null ? `R0 ${row.r0Plat.toLocaleString()}p` : ''}
                        {row.r0Plat !== null && row.maxPlat !== null ? ' · ' : ''}
                        {row.maxPlat !== null ? `Max ${row.maxPlat.toLocaleString()}p` : ''}
                      </span>}
                    </>}
                </div>
                <span className="af-sub">How to get ›</span>
              </button>
            </li>
          })}
        </ul>
        {visible.length > shown && <button type="button" className="stamp af-more" onClick={() => setShown(shown + PAGE)}>Show more ({visible.length - shown} left)</button>}
      </div>
      <aside className="af-side" aria-label="Upgrade details and plan">
        {chosen && <section className="mod-detail" aria-label={chosen.mod.name}>
          <div className="riven-detail-head">
            {chosen.mod.image ? <img src={chosen.mod.image} alt=""/> : <span/>}
            <div>
              <h2>{chosen.mod.name}</h2>
              <p className="af-sub">{chosen.mod.kind}, {chosen.mod.rarity}{chosen.copies > 0
                ? chosen.arcane
                  ? ` · Rank ${chosen.rank}/${chosen.mod.max_rank} (${chosen.equivHeld}/${chosen.maxCopies} R0 equiv)`
                  : ` · Rank ${chosen.rank}/${chosen.mod.max_rank} (${chosen.copies} held)`
                : ' · Not owned'}</p>
              {(chosen.r0Plat !== null || chosen.maxPlat !== null) && <p className="af-sub">
                Market: {chosen.r0Plat !== null ? `R0 ${chosen.r0Plat.toLocaleString()}p` : 'R0 –'}
                {' · '}
                {chosen.maxPlat !== null ? `Max ${chosen.maxPlat.toLocaleString()}p` : 'Max –'}
                {chosen.platToFinish !== null ? ` · ~${chosen.platToFinish.toLocaleString()}p to finish` : ''}
              </p>}
            </div>
            <button type="button" className="riven-close" aria-label="Close upgrade details" onClick={() => setSelected(null)}>×</button>
          </div>
          <WikiGuide key={chosen.mod.name} title={chosen.mod.name} heading="How to get" empty={`The wiki has no how-to-get section for this ${chosen.arcane ? 'arcane' : 'mod'}.`} compact/>
        </section>}
        <h2>Your upgrade plan <small className="af-sub">{planned.length}</small></h2>
        {planned.length === 0
          ? <p className="prose">Star mods or arcanes to plan their max-rank upgrades.</p>
          : <>
            <p className="af-sub">
              {readyCount} ready to upgrade
              {planArcaneCopies > 0 ? ` · ${planArcaneCopies} R0 arcane ${planArcaneCopies === 1 ? 'copy' : 'copies'} needed` : ''}
              {planArcanePlat > 0 ? ` (~${planArcanePlat.toLocaleString()}p)` : ''}
            </p>
            <ul className="timer-list">
              {planned.map(row => <li key={row.mod.unique_name}>
                <span>
                  <b>{row.mod.name}</b>
                  <small>{row.arcane
                    ? (row.copies > 0 && row.rank >= row.mod.max_rank
                      ? 'Maxed'
                      : row.copiesNeeded === 0
                        ? `Rank ${row.rank}/${row.mod.max_rank} · Ready to fuse`
                        : `${row.equivHeld}/${row.maxCopies} R0 · ${row.copiesNeeded} needed${row.platToFinish !== null ? ` (~${row.platToFinish.toLocaleString()}p)` : ''}`)
                    : (row.copies === 0 ? 'Not owned' : row.endo === 0 ? 'Maxed' : `Rank ${row.rank}/${row.mod.max_rank} · ${row.endo.toLocaleString()} Endo`)}</small>
                </span>
                <button type="button" className="af-star" aria-pressed="true" aria-label={`Remove ${row.mod.name}`} onClick={() => toggle(row.mod.unique_name)}>★</button>
              </li>)}
            </ul>
          </>}
      </aside>
    </div>
  </section>
}
