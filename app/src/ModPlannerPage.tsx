import { useEffect, useMemo, useState } from 'react'
import { getModPlanner, type AppView, type ModInfo, type ModPlannerView } from './backend'
import { WikiGuide } from './FoundryPage'

type Filter = 'all' | 'notmaxed' | 'owned' | 'missing'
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

function readPlan(): string[] {
  try { return JSON.parse(localStorage.getItem(PLAN_KEY) ?? '[]') as string[] } catch { return [] }
}
function writePlan(plan: string[]) {
  try { localStorage.setItem(PLAN_KEY, JSON.stringify(plan)) } catch { /* the plan just isn't remembered */ }
}

interface Row { mod: ModInfo; copies: number; rank: number; endo: number; credits: number }

/** Mod Planner: every mod, what you hold, and the Endo and credits to max it. */
export default function ModPlannerPage({ view }: { view: AppView }) {
  const [data, setData] = useState<ModPlannerView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [filter, setFilter] = useState<Filter>('all')
  const [kind, setKind] = useState('All')
  const [search, setSearch] = useState('')
  const [shown, setShown] = useState(PAGE)
  const [plan, setPlan] = useState<string[]>(readPlan)
  const [selected, setSelected] = useState<string | null>(null)

  useEffect(() => {
    let active = true
    Promise.resolve().then(getModPlanner).then(next => { if (active) setData(next) }).catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [])

  // Copies held and the best rank among them, per mod.
  const held = useMemo(() => {
    const map = new Map<string, { copies: number; rank: number }>()
    for (const item of view.collection.items) {
      if (item.category !== 'mod') continue
      const path = item.id.split('#')[0]
      const row = map.get(path) ?? { copies: 0, rank: 0 }
      row.copies += item.quantity
      row.rank = Math.max(row.rank, item.rank ?? 0)
      map.set(path, row)
    }
    return map
  }, [view.collection.items])

  // The catalogue lists some mods twice under one name (old and PvP copies). Show one card per
  // name, counting copies of every variant, ranked by the variant you hold most of.
  const rows: Row[] = useMemo(() => {
    const byName = new Map<string, Row>()
    for (const mod of data?.mods ?? []) {
      const own = held.get(mod.unique_name)
      const copies = own?.copies ?? 0
      const rank = Math.min(own?.rank ?? 0, mod.max_rank)
      const seen = byName.get(mod.name)
      if (!seen) {
        byName.set(mod.name, { mod, copies, rank, endo: 0, credits: 0 })
        continue
      }
      const total = seen.copies + copies
      // Keep the variant you actually hold, at its best rank.
      if (copies > 0 && (seen.copies === 0 || rank > seen.rank)) byName.set(mod.name, { mod, copies: total, rank, endo: 0, credits: 0 })
      else seen.copies = total
    }
    return [...byName.values()].map(row => {
      const endo = endoToMax(row.mod.rarity, row.rank, row.mod.max_rank)
      return { ...row, endo, credits: creditsFor(endo) }
    })
  }, [data, held])

  const kinds = useMemo(() => ['All', ...[...new Set(rows.map(row => row.mod.kind))].sort()], [rows])
  const query = search.trim().toLowerCase()
  const visible = rows
    .filter(row => kind === 'All' || row.mod.kind === kind)
    .filter(row => !query || row.mod.name.toLowerCase().includes(query))
    .filter(row => filter === 'all' || (filter === 'missing' ? row.copies === 0 : filter === 'owned' ? row.copies > 0 && row.rank < row.mod.max_rank : row.rank < row.mod.max_rank))

  const ownedTypes = rows.filter(row => row.copies > 0)
  const maxed = ownedTypes.filter(row => row.rank >= row.mod.max_rank).length
  const planned = rows.filter(row => plan.includes(row.mod.unique_name))
  const planEndo = planned.reduce((sum, row) => sum + (row.copies > 0 ? row.endo : 0), 0)
  const planCredits = creditsFor(planEndo)
  const endo = data?.endo ?? null
  const credits = data?.credits ?? null
  const chosen = useMemo(() => rows.find(row => row.mod.unique_name === selected) ?? null, [rows, selected])

  function toggle(path: string) {
    const next = plan.includes(path) ? plan.filter(entry => entry !== path) : [...plan, path]
    setPlan(next)
    writePlan(next)
  }

  return <section className="page" aria-labelledby="modplanner-title">
    <div className="mark-head"><h1 id="modplanner-title" className="mark">Mod upgrades</h1></div>
    {error && <p className="error-banner" role="alert">{error}</p>}
    <div className="af-tiles">
      <div className="af-tile"><small>Mods at max rank</small><b>{maxed.toLocaleString()}<small>/ {rows.length.toLocaleString()}</small></b>
        <div className="af-bar"><span style={{ width: `${rows.length ? maxed / rows.length * 100 : 0}%` }}/></div><small>{ownedTypes.length} owned types</small></div>
      <div className="af-tile"><small>Endo owned / needed for plan</small><b>{endo === null ? '–' : endo.toLocaleString()}<small>/ {planEndo.toLocaleString()}</small></b>
        <small>{endo === null ? 'Sync your inventory to see Endo' : endo >= planEndo ? `${(endo - planEndo).toLocaleString()} extra to spare` : `${(planEndo - endo).toLocaleString()} short`}</small></div>
      <div className="af-tile"><small>Credits owned / needed for plan</small><b>{credits === null ? '–' : credits.toLocaleString()}<small>/ {planCredits.toLocaleString()}</small></b>
        <small>{credits === null ? 'Sync your inventory to see credits' : credits >= planCredits ? `${(credits - planCredits).toLocaleString()} extra to spare` : `${(planCredits - credits).toLocaleString()} short`}</small></div>
    </div>
    <div className="af-split">
      <div className="page">
        <div className="af-controls">
          <label className="search-slot"><input type="search" value={search} onChange={event => { setSearch(event.target.value); setShown(PAGE) }} placeholder="Search mods" aria-label="Search mods"/></label>
          <select value={kind} onChange={event => { setKind(event.target.value); setShown(PAGE) }} aria-label="Mod type">
            {kinds.map(entry => <option key={entry} value={entry}>{entry === 'All' ? 'All types' : entry}</option>)}
          </select>
        </div>
        <div className="tally" role="group" aria-label="Show">
          {([['all', 'All mods'], ['notmaxed', 'Not maxed'], ['owned', 'Owned, not maxed'], ['missing', 'Not owned']] as const).map(([value, label]) =>
            <button type="button" key={value} aria-pressed={filter === value} onClick={() => { setFilter(value); setShown(PAGE) }}>{label}</button>)}
        </div>
        <p className="register-line">{data ? `${visible.length.toLocaleString()} mods` : 'Loading mods…'}</p>
        <ul className="af-grid">
          {visible.slice(0, shown).map(row => <li key={row.mod.unique_name} className={selected === row.mod.unique_name ? 'af-card mod-card current' : 'af-card mod-card'}>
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
                <div className="af-bar"><span style={{ width: `${row.copies === 0 ? 0 : row.mod.max_rank > 0 ? row.rank / row.mod.max_rank * 100 : 100}%` }}/></div>
                <span>{row.endo === 0 && row.copies > 0 ? 'Max rank owned' : `${row.endo.toLocaleString()} Endo to max`}</span>
                <span>{row.credits.toLocaleString()} credits to max</span>
              </div>
              <span className="af-sub">How to get ›</span>
            </button>
          </li>)}
        </ul>
        {visible.length > shown && <button type="button" className="stamp af-more" onClick={() => setShown(shown + PAGE)}>Show more ({visible.length - shown} left)</button>}
      </div>
      <aside className="af-side" aria-label="Mod details and upgrade plan">
        {chosen && <section className="mod-detail" aria-label={chosen.mod.name}>
          <div className="riven-detail-head">
            {chosen.mod.image ? <img src={chosen.mod.image} alt=""/> : <span/>}
            <div>
              <h2>{chosen.mod.name}</h2>
              <p className="af-sub">{chosen.mod.kind}, {chosen.mod.rarity}{chosen.copies > 0 ? ` · Rank ${chosen.rank}/${chosen.mod.max_rank} (${chosen.copies} held)` : ' · Not owned'}</p>
            </div>
            <button type="button" className="riven-close" aria-label="Close mod details" onClick={() => setSelected(null)}>×</button>
          </div>
          <WikiGuide key={chosen.mod.name} title={chosen.mod.name} heading="How to get" empty="The wiki has no how-to-get section for this mod." compact/>
        </section>}
        <h2>Your upgrade plan <small className="af-sub">{planned.length}</small></h2>
        {planned.length === 0
          ? <p className="prose">Star mods to plan their max-rank upgrades.</p>
          : <>
            <p className="af-sub">{planned.filter(row => row.copies > 0 && row.endo > 0 && endo !== null && row.endo <= endo).length} ready to upgrade</p>
            <ul className="timer-list">
              {planned.map(row => <li key={row.mod.unique_name}>
                <span><b>{row.mod.name}</b><small>{row.copies === 0 ? 'Not owned' : row.endo === 0 ? 'Maxed' : `Rank ${row.rank}/${row.mod.max_rank} · ${row.endo.toLocaleString()} Endo`}</small></span>
                <button type="button" className="af-star" aria-pressed="true" aria-label={`Remove ${row.mod.name}`} onClick={() => toggle(row.mod.unique_name)}>★</button>
              </li>)}
            </ul>
          </>}
      </aside>
    </div>
  </section>
}
