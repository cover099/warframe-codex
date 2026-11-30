import { useEffect, useMemo, useState } from 'react'
import { getRelics, type RelicReward, type RelicValue, type RelicsView } from './backend'
import './relics-planner.css'

const IMAGE_BASE = 'https://raw.githubusercontent.com/WFCD/warframe-items/master/data/img/'
const TIERS = ['Intact', 'Exceptional', 'Flawless', 'Radiant'] as const
const TIER_SHORT = ['int', 'exc', 'flaw', 'rad'] as const
const ERAS = ['Lith', 'Meso', 'Neo', 'Axi', 'Requiem'] as const

type Chances = [number, number, number, number]
type MasteryState = 'needed' | 'owned' | 'mastered'

// The planner fields `get_relics` adds to each relic. Declared here until backend.ts carries them.
export interface PlannedRelicReward extends RelicReward {
  /** The unmastered Prime this part goes towards, only while the account still needs it. */
  needed_for: string | null
  /** Copies of this slot still short, only while needed. */
  needed_missing: number | null
  mastery_state: MasteryState | null
}
export interface PlannedRelic extends Omit<RelicValue, 'rewards'> {
  rewards: PlannedRelicReward[]
  /** Distinct rewards still needed for an unmastered Prime, most common first. */
  needed_parts: string[]
  /** Percent chance one run drops any needed part, per refinement. */
  needed_chance: Chances
  /** The best of `needed_chance` among the refinements held, intact when none is. */
  needed_held_chance: number
  needed_best_chance: number
}
export interface PlannedRelicsView extends Omit<RelicsView, 'relics'> {
  /** Where needs come from: this run's sync, the saved collection, or nowhere. */
  mastery: 'live' | 'saved' | 'none'
  relics: PlannedRelic[]
}

/** Read the planner fields, defaulting each one so an older backend reads as "nothing needed". */
function planned(view: RelicsView): PlannedRelicsView {
  const raw = view as RelicsView & Partial<Pick<PlannedRelicsView, 'mastery'>>
  return {
    ...view,
    mastery: raw.mastery ?? 'none',
    relics: view.relics.map(value => {
      const relic = value as RelicValue & Partial<PlannedRelic>
      const needed_chance = relic.needed_chance ?? [0, 0, 0, 0]
      return {
        ...relic,
        rewards: relic.rewards.map(reward => ({ needed_for: null, needed_missing: null, mastery_state: null, ...reward })),
        needed_parts: relic.needed_parts ?? [],
        needed_chance,
        needed_held_chance: relic.needed_held_chance ?? needed_chance[0],
        needed_best_chance: relic.needed_best_chance ?? needed_chance[3],
      }
    }),
  }
}

type SortKey = 'intact' | 'radiant' | 'radshare' | 'gain' | 'ducats' | 'held' | 'need' | 'name'
/** Each sort ranks by its keys in turn, highest first. */
const sorts: Array<{ key: SortKey; label: string; rank: (relic: PlannedRelic) => readonly number[] }> = [
  { key: 'intact', label: 'Intact run', rank: relic => [relic.platinum_per_run[0]] },
  { key: 'radiant', label: 'Radiant run', rank: relic => [relic.platinum_per_run[3]] },
  { key: 'radshare', label: 'Radshare', rank: relic => [relic.radshare] },
  { key: 'gain', label: 'Refine gain', rank: relic => [relic.refine_gain] },
  { key: 'ducats', label: 'Ducats', rank: relic => [relic.ducats_per_run[0]] },
  { key: 'held', label: 'Held', rank: relic => [total(relic)] },
  // The odds at the refinement the player can run first, then what refining would reach, then
  // what the run is worth when it does not drop a needed part.
  { key: 'need', label: 'Need chance', rank: relic => [relic.needed_held_chance, relic.needed_chance[3], relic.platinum_per_run[3]] },
  { key: 'name', label: 'Name', rank: () => [] },
]
type Vault = 'all' | 'available' | 'vaulted'

const byName = (a: PlannedRelic, b: PlannedRelic) => a.name.localeCompare(b.name, undefined, { numeric: true })
function compareRank(a: readonly number[], b: readonly number[]) {
  for (let index = 0; index < Math.max(a.length, b.length); index++) {
    const delta = (b[index] ?? 0) - (a[index] ?? 0)
    if (delta) return delta
  }
  return 0
}

const total = (relic: PlannedRelic) => relic.held.reduce((sum, count) => sum + count, 0)
const plat = (value: number) => `${value.toFixed(1)}p`
const percent = (value: number) => `${Math.round(value)}%`
const needs = (relic: PlannedRelic) => relic.needed_parts.length > 0

/** The refinement `needed_held_chance` comes from: the best one held, intact when none is. */
function heldTier(relic: PlannedRelic) {
  let best = -1
  relic.held.forEach((count, index) => {
    if (count > 0 && (best < 0 || relic.needed_chance[index] > relic.needed_chance[best])) best = index
  })
  return Math.max(best, 0)
}

/** "Wisp Prime Chassis" for "Wisp Prime Chassis Blueprint", but never trimmed down to the parent's own name. */
function shortPart(name: string, parent: string | null | undefined) {
  const trimmed = name.replace(/ Blueprint$/, '')
  return trimmed === parent ? name : trimmed
}

function needLabel(relic: PlannedRelic) {
  const odds = `${percent(relic.needed_held_chance)} ${TIER_SHORT[heldTier(relic)]}`
  if (relic.needed_parts.length === 1) {
    const [part] = relic.needed_parts
    const parent = relic.rewards.find(reward => reward.name === part)?.needed_for
    return `Needs ${shortPart(part, parent)} · ${odds}`
  }
  return `Needs ${relic.needed_parts.length} · ${odds}`
}

export default function RelicsPage() {
  const [data, setData] = useState<PlannedRelicsView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [search, setSearch] = useState('')
  const [era, setEra] = useState<string>('all')
  const [vault, setVault] = useState<Vault>('all')
  const [needOnly, setNeedOnly] = useState(false)
  const [sort, setSort] = useState<SortKey>('intact')
  const [open, setOpen] = useState<string | null>(null)

  useEffect(() => {
    let active = true
    getRelics()
      .then(next => { if (active) setData(planned(next)) })
      .catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [])

  // Every filter but the planner's: the toggle counts what it would leave.
  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase()
    return (data?.relics ?? [])
      .filter(relic => era === 'all' || relic.era === era)
      .filter(relic => vault === 'all' || (vault === 'vaulted') === relic.vaulted)
      .filter(relic => !needle || relic.name.toLowerCase().includes(needle) || relic.rewards.some(reward => reward.name.toLowerCase().includes(needle)))
  }, [data, search, era, vault])
  const needCount = useMemo(() => filtered.filter(needs).length, [filtered])

  const visible = useMemo(() => {
    const by = sorts.find(option => option.key === sort) ?? sorts[0]
    return (needOnly ? filtered.filter(needs) : [...filtered])
      .sort((a, b) => compareRank(by.rank(a), by.rank(b)) || byName(a, b))
  }, [filtered, needOnly, sort])

  return <section className="page" aria-labelledby="relics-title">
    <div className="mark-head">
      <h1 id="relics-title" className="mark">Relics</h1>
      <p className="prose">Every relic held, valued to open: the average a run returns at each refinement, what refining adds, what a radiant share returns, and the odds of a Prime part you still need for mastery.</p>
    </div>

    {error && <p className="error-banner" role="alert">{error}</p>}

    {!data
      ? !error && <p className="prose">Loading relics…</p>
      : !data.table_ready
        ? <Empty title="The relic table is not downloaded yet" detail="It downloads with the item catalog. Refresh the inventory once while online."/>
        : <div className="register">
          <div className="register-controls">
            <label className="search-slot">
              <svg className="punch-glyph" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="square"><circle cx="10.5" cy="10.5" r="7"/><path d="M15.5 15.5 22 22"/></svg>
              <span className="sr-only">Search relics</span>
              <input type="search" aria-label="Search relics" placeholder="Search relics or rewards…" value={search} onChange={event => setSearch(event.target.value)}/>
            </label>
            <div className="tally" role="group" aria-label="Era">
              {(['all', ...ERAS] as const).map(value => <button type="button" key={value} aria-pressed={era === value} onClick={() => setEra(value)}>{value === 'all' ? 'All' : value}</button>)}
            </div>
            <div className="tally" role="group" aria-label="Vaulted">
              {([['all', 'Any'], ['available', 'Droppable'], ['vaulted', 'Vaulted']] as const).map(([value, label]) => <button type="button" key={value} aria-pressed={vault === value} onClick={() => setVault(value)}>{label}</button>)}
            </div>
            <div className="tally relic-plan-toggle" role="group" aria-label="Mastery">
              <button type="button" aria-pressed={needOnly} onClick={() => setNeedOnly(on => !on)}
                title={data.mastery === 'none' ? 'Needs the item catalog and an inventory sync to know what is unmastered' : 'Only relics that drop a Prime part you still need for mastery'}>
                Drops unmastered <small>{needCount}</small>
              </button>
            </div>
          </div>
          <div className="sort-slot" role="group" aria-label="Sort relics">
            <span>Sort</span>
            <div className="tally">
              {sorts.map(option => <button type="button" key={option.key} aria-pressed={sort === option.key} onClick={() => setSort(option.key)}>{option.label}</button>)}
            </div>
          </div>
          <div className="register-bar">
            <span className="register-line">
              {visible.length} of {data.relics.length} relics
              {data.prices_ready
                ? data.prices_date ? ` · prices are what items sold for on ${data.prices_date}` : ''
                : ' · prices not loaded yet, values read 0'}
              {data.mastery === 'saved' && ' · needs read from the saved collection'}
            </span>
          </div>

          {visible.length
            ? <ul className="relic-list" aria-label="Relics">
              {visible.map(relic => <li key={relic.name}>
                <RelicRow relic={relic} open={open === relic.name} onToggle={() => setOpen(current => current === relic.name ? null : relic.name)}/>
              </li>)}
            </ul>
            : <Empty
              title={needOnly && filtered.length ? 'No relics drop a part you still need' : 'No relics match'}
              detail={data.relics.length ? 'Try another search or filter.' : 'This account holds no relics.'}/>}
        </div>}
  </section>
}

function RelicRow({ relic, open, onToggle }: { relic: PlannedRelic; open: boolean; onToggle: () => void }) {
  const [artFailed, setArtFailed] = useState(false)
  const held = TIERS.map((tier, index) => [tier, relic.held[index]] as const).filter(([, count]) => count > 0)
  return <div className={open ? 'relic-row open' : 'relic-row'}>
    <button type="button" className="relic-summary" aria-expanded={open} onClick={onToggle}>
      <span className="relic-name">
        {relic.image_name && !artFailed && <img src={IMAGE_BASE + relic.image_name} alt="" onError={() => setArtFailed(true)}/>}
        <span>
          <b>{relic.name}</b>
          {relic.vaulted ? <em className="relic-vaulted">Vaulted</em> : <em className="relic-droppable">Droppable</em>}
          {needs(relic) && <em className="relic-need" title={`Still needed: ${relic.needed_parts.join(', ')}. ${TIERS.map((tier, index) => `${tier} ${percent(relic.needed_chance[index])}`).join(' · ')}`}>{needLabel(relic)}</em>}
          <small>{held.map(([tier, count]) => `${count} ${tier}`).join(' · ')}</small>
        </span>
      </span>
      <Figure label="Intact run" value={plat(relic.platinum_per_run[0])}/>
      <Figure label="Radiant run" value={plat(relic.platinum_per_run[3])}/>
      <Figure label="Refine gain" value={`${relic.refine_gain >= 0 ? '+' : ''}${plat(relic.refine_gain)}`} tone={relic.refine_gain >= 1 ? 'good' : undefined}/>
      <Figure label="Radshare" value={plat(relic.radshare)}/>
      <Figure label="Ducats" value={relic.ducats_per_run[0].toFixed(0)}/>
    </button>
    {open && <div className="relic-detail">
      <table>
        <thead>
          <tr><th scope="col">Reward</th><th scope="col">Plat</th><th scope="col">Ducats</th>{TIERS.map(tier => <th scope="col" key={tier}>{tier}</th>)}</tr>
        </thead>
        <tbody>
          {relic.rewards.map(reward => <tr key={reward.name} className={reward.needed_for ? `${reward.rarity} relic-reward-needed` : reward.rarity}>
            <th scope="row">
              <span className={`rarity-dot ${reward.rarity}`} title={reward.rarity}/>{reward.name}
              <MasteryTag reward={reward}/>
            </th>
            <td>{reward.platinum === null ? '–' : `${reward.platinum}p`}</td>
            <td>{reward.ducats ?? '–'}</td>
            {reward.chances.map((chance, index) => <td key={TIERS[index]}>{chance ? `${chance}%` : '–'}</td>)}
          </tr>)}
        </tbody>
        <tfoot>
          <tr><th scope="row">Average per run</th><td/><td/>{relic.platinum_per_run.map((value, index) => <td key={TIERS[index]}>{plat(value)}</td>)}</tr>
          {needs(relic) && <tr className="relic-need-odds"><th scope="row">Chance of a needed part</th><td/><td/>{relic.needed_chance.map((value, index) => <td key={TIERS[index]}>{value ? `${+value.toFixed(2)}%` : '–'}</td>)}</tr>}
        </tfoot>
      </table>
      {relic.unpriced > 0 && <p className="relic-note">{relic.unpriced} reward{relic.unpriced === 1 ? ' has' : 's have'} no market price and count as 0p.</p>}
    </div>}
  </div>
}

function MasteryTag({ reward }: { reward: PlannedRelicReward }) {
  if (reward.needed_for) {
    const short = reward.needed_missing && reward.needed_missing > 1 ? ` · ${reward.needed_missing} short` : ''
    return <span className="relic-need-for" title={`Still needed to build ${reward.needed_for}`}>{reward.needed_for}{short}</span>
  }
  if (reward.mastery_state === 'mastered') return <span className="relic-mastery-state">Mastered</span>
  if (reward.mastery_state === 'owned') return <span className="relic-mastery-state">Owned</span>
  return null
}

function Figure({ label, value, tone }: { label: string; value: string; tone?: 'good' }) {
  return <span className={tone ? `relic-figure ${tone}` : 'relic-figure'}><small>{label}</small><b>{value}</b></span>
}

function Empty({ title, detail }: { title: string; detail: string }) {
  return <div className="empty-state">
    <span className="void-mark" aria-hidden="true"/>
    <h2>{title}</h2>
    <p>{detail}</p>
  </div>
}
