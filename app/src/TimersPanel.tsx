import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { getArbitrations, getWorldTimers, type Arbitration, type WorldTimers } from './backend'
import BaroStockPanel, { type BaroTrader } from './BaroStockPanel'
import WeeklyChecklist from './WeeklyChecklist'
import {
  FISSURE_TIERS,
  matchingRulesForFissure,
  useWorldAlertSettings,
} from './worldAlerts'
import './timers-extras.css'

/** "44m 10s", "3h 12m", "8d 17h". */
function countdown(seconds: number) {
  const s = Math.max(0, Math.floor(seconds))
  const d = Math.floor(s / 86400)
  const h = Math.floor((s % 86400) / 3600)
  const m = Math.floor((s % 3600) / 60)
  if (d) return `${d}d ${h}h`
  if (h) return `${h}h ${m}m`
  return `${m}m ${s % 60}s`
}

export type WorldSubView = 'timers' | 'fissures' | 'weekly'
type FissureKind = 'normal' | 'steel' | 'storm'

interface Props {
  /** When set, shows only that focused sub-page (driven by the sidebar's World menu). */
  view?: WorldSubView
  /** When the inventory was last synced: a new value refetches, so the weekly ticks follow it. */
  syncedAt?: number | null
  /** Jump to the unified Notifications page (e.g. after saving a fissure watch rule). */
  onOpenNotifications?: () => void
}

const HEADING: Record<WorldSubView, { title: string; subtitle: string }> = {
  timers: {
    title: 'World timers',
    subtitle: "Open-world cycles, traders, resets, void fissures, Sortie, Archon Hunt, alerts and invasions.",
  },
  fissures: {
    title: 'Void fissures',
    subtitle: 'Live Normal, Steel Path, and Void Storm fissures with tier, mission, and location filters.',
  },
  weekly: {
    title: 'Weekly checklist',
    subtitle: 'Auto-synced weekly chores, customizable vendor list, and live Nightwave acts.',
  },
}

/** World Timers, Fissures, Baro stock, Weekly Checklist and Nightwave views. */
export default function TimersPanel({ view, syncedAt = null, onOpenNotifications }: Props = {}) {
  const [world, setWorld] = useState<WorldTimers | null>(null)
  const [arbys, setArbys] = useState<Arbitration[]>([])
  const [error, setError] = useState<string | null>(null)
  const [internalTab, setInternalTab] = useState<WorldSubView>('timers')
  const [kind, setKind] = useState<FissureKind>('normal')
  const [tierFilter, setTierFilter] = useState<string>('All')
  const [missionFilter, setMissionFilter] = useState<string>('All')
  const [fissureSearch, setFissureSearch] = useState('')
  const [now, setNow] = useState(() => Date.now() / 1000)
  const [baroOpen, setBaroOpen] = useState(false)
  const [weekly, setWeekly] = useState({ done: 0, total: 0 })
  const [alertSettings, saveAlerts] = useWorldAlertSettings()
  const onWeeklyProgress = useCallback((done: number, total: number) => setWeekly({ done, total }), [])

  const tab: WorldSubView = view ?? internalTab

  useEffect(() => {
    let active = true
    const load = () => {
      Promise.resolve().then(getWorldTimers)
        .then(next => { if (active) { setWorld(next); setError(null) } })
        .catch(reason => { if (active) setError(String(reason)) })
      Promise.resolve().then(() => getArbitrations(3))
        .then(next => { if (active) setArbys(next.arbitrations) })
        .catch(() => {})
    }
    load()
    const reload = setInterval(load, 120_000)
    const tick = setInterval(() => setNow(Date.now() / 1000), 1000)
    return () => { active = false; clearInterval(reload); clearInterval(tick) }
  }, [])

  // The mount's own fetch already covers the sync it was given; only a later one refetches.
  const seenSync = useRef(syncedAt)
  useEffect(() => {
    if (seenSync.current === syncedAt) return
    seenSync.current = syncedAt
    let active = true
    Promise.resolve().then(getWorldTimers)
      .then(next => { if (active) { setWorld(next); setError(null) } })
      .catch(() => {})
    return () => { active = false }
  }, [syncedAt])

  // A cycle that has run out shows its next state until the next fetch catches up.
  const cycles = world?.cycles.map(cycle => cycle.ends > now || !cycle.next ? cycle : { ...cycle, state: cycle.next, next: null }) ?? []
  const current = arbys.find(arby => arby.start <= now && arby.end > now)
  const next = arbys.find(arby => arby.start > now)
  const baro = world?.baro as BaroTrader | null | undefined
  const baroHere = !!baro && baro.arrives <= now && baro.leaves > now
  const stock = baroHere ? baro.inventory ?? [] : []
  const showStock = baroOpen && stock.length > 0
  const alerts = (world?.alerts ?? []).filter(alert => alert.ends > now)
  const invasions = world?.invasions ?? []
  const modeFissures = useMemo(
    () => (world?.fissures ?? []).filter(fissure => fissure.ends > now && (
      kind === 'storm' ? fissure.storm : kind === 'steel' ? fissure.hard && !fissure.storm : !fissure.hard && !fissure.storm)),
    [world, now, kind],
  )
  const fissureMissions = useMemo(
    () => ['All', ...[...new Set(modeFissures.map(f => f.mission).filter(Boolean))].sort()],
    [modeFissures],
  )
  const effectiveMission = fissureMissions.includes(missionFilter) ? missionFilter : 'All'
  const fissureQuery = fissureSearch.trim().toLowerCase()
  const fissures = modeFissures.filter(fissure =>
    (tierFilter === 'All' || fissure.tier.toLowerCase() === tierFilter.toLowerCase())
    && (effectiveMission === 'All' || fissure.mission === effectiveMission)
    && (!fissureQuery || `${fissure.node} ${fissure.mission} ${fissure.enemy} ${fissure.tier}`.toLowerCase().includes(fissureQuery)),
  )
  const canWatchFilter = tierFilter !== 'All' || effectiveMission !== 'All' || fissureQuery.length > 0

  function watchCurrentFilter() {
    saveAlerts({
      ...alertSettings,
      fissuresEnabled: true,
      fissureRules: [
        ...alertSettings.fissureRules,
        {
          id: `rule-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`,
          mode: kind,
          tier: tierFilter === 'All' ? 'any' : tierFilter,
          mission: effectiveMission === 'All' ? 'any' : effectiveMission,
          nodeQuery: fissureSearch.trim(),
          enabled: true,
        },
      ],
    })
    onOpenNotifications?.()
  }

  const head = view ? HEADING[view] : {
    title: 'Timers & Weekly',
    subtitle: "World cycles, resets, fissures, Baro Ki'Teer stock, weekly checklist and Nightwave acts.",
  }

  return <section className="page timers-page" aria-label="Timers and events">
    <div className="timers-header">
      <div className="mark-head">
        <h1 className="mark">{head.title}</h1>
        <p className="prose">{head.subtitle}</p>
      </div>
      {!view && <div className="timers-tabs" role="group" aria-label="Panel">
        <button type="button" aria-pressed={tab === 'timers'} onClick={() => setInternalTab('timers')}>Timers &amp; events</button>
        <button type="button" aria-pressed={tab === 'fissures'} onClick={() => setInternalTab('fissures')}>Fissures</button>
        <button type="button" aria-pressed={tab === 'weekly'} onClick={() => setInternalTab('weekly')}>
          Weekly{weekly.total > 0 && <span className="weekly-badge">{` ${weekly.done}/${weekly.total}`}</span>}
        </button>
      </div>}
    </div>
    {error && !world && <p className="timers-note">{error}</p>}
    {!world && !error && <p className="timers-note">Loading timers…</p>}

    {world && tab === 'timers' && showStock && baro && <BaroStockPanel trader={baro} onClose={() => setBaroOpen(false)} />}

    {world && tab === 'timers' && !showStock && <div className="timers-sections">
      <div className="timers-block">
        <h3 className="timers-head">World cycles</h3>
        <div className="timers-grid">
          {cycles.map(cycle => <div key={cycle.place} className={`timer-card cycle cycle-${cycle.state.toLowerCase()}`}>
            <b>{cycle.place}</b>
            <small>{cycle.detail}</small>
            <span className="cycle-row"><span className="cycle-state">{cycle.state}</span><span className="timer-left">{countdown(cycle.ends - now)}</span></span>
          </div>)}
        </div>
      </div>

      <div className="world-bento">
        <div className="world-panel">
          <h3 className="timers-head">Traders</h3>
          <div className="timers-block">
            {world.varzia && world.varzia.leaves > now && <div className="timer-card">
              <b>Prime Resurgence</b>
              <small>{world.varzia.name}</small>
              <span className="timer-left">Ends in {countdown(world.varzia.leaves - now)}</span>
            </div>}
            {baro && (stock.length > 0
              ? <button type="button" className="timer-card baro-card" onClick={() => setBaroOpen(true)}>
                <b>{baro.name}</b>
                <small>Here until {countdown(baro.leaves - now)}, {baro.location}</small>
                <span className="baro-cta">{stock.length} items · View stock</span>
              </button>
              : <div className="timer-card">
                <b>{baro.name}</b>
                <small>{baro.arrives > now
                  ? `Arrives in ${countdown(baro.arrives - now)}`
                  : `Here until ${countdown(baro.leaves - now)}, ${baro.location}`}</small>
              </div>)}
          </div>
        </div>

        <div className="world-panel">
          <h3 className="timers-head">Arbitrations</h3>
          {current || next
            ? <div className="timers-block">
              {current && <div className="timer-card">
                <small>Current {current.tier && <em className={`arby-tier tier-${current.tier.toLowerCase()}`}>{current.tier}</em>}</small>
                <b>{current.mission}</b>
                <small>{current.name}, {current.planet}</small>
                <span className="timer-left">{countdown(current.end - now)} left</span>
              </div>}
              {next && <div className="timer-card">
                <small>Next {next.tier && <em className={`arby-tier tier-${next.tier.toLowerCase()}`}>{next.tier}</em>}</small>
                <b>{next.mission}</b>
                <small>{next.name}, {next.planet}</small>
                <span className="timer-left">in {countdown(next.start - now)}</span>
              </div>}
            </div>
            : <p className="timers-note">No arbitration schedule loaded.</p>}
        </div>

        <div className="world-panel">
          <h3 className="timers-head">Resets</h3>
          <ul className="timer-list">
            {world.resets.filter(reset => reset.ends > now).map(reset => <li key={reset.name}>
              <span><b>{reset.name}</b>{reset.detail && <small>{reset.detail}</small>}</span>
              <span className="timer-left">{countdown(reset.ends - now)}</span>
            </li>)}
          </ul>
        </div>
      </div>

      {alerts.length > 0 && <div className="world-panel">
        <h3 className="timers-head">Active alerts</h3>
        <ul className="timer-list">
          {alerts.map(alert => <li key={alert.id} className="invasion-notable">
            <span>
              <b>{alert.reward}</b>
              <small>{alert.mission} · {alert.node} ({alert.faction})</small>
            </span>
            <span className="timer-left">{countdown(alert.ends - now)}</span>
          </li>)}
        </ul>
      </div>}

      {view === 'timers' && <div className="world-panel">
        <div className="world-panel-head">
          <h3 className="timers-head">Void fissures</h3>
          <small>{fissures.length} {fissures.length === 1 ? 'fissure' : 'fissures'}</small>
        </div>
        <div className="fissures-filter-row">
          <div className="timers-tabs small" role="group" aria-label="Fissure type">
            {([['normal', 'Normal'], ['steel', 'Steel Path'], ['storm', 'Void Storms']] as const).map(([value, label]) =>
              <button type="button" key={value} aria-pressed={kind === value} onClick={() => setKind(value)}>{label}</button>)}
          </div>
          <div className="timers-tabs small" role="group" aria-label="Fissure tier">
            {(['All', ...FISSURE_TIERS] as const).map(tier =>
              <button type="button" key={tier} aria-pressed={tierFilter === tier} onClick={() => setTierFilter(tier)}>{tier}</button>)}
          </div>
        </div>
        <div className="fissures-search-row">
          <input
            type="search"
            value={fissureSearch}
            onChange={event => setFissureSearch(event.target.value)}
            placeholder="Filter by planet, node, or enemy (e.g. Kuva, Zariman, Lua)"
            aria-label="Filter fissures"
          />
          <select value={effectiveMission} onChange={event => setMissionFilter(event.target.value)} aria-label="Mission type">
            {fissureMissions.map(m => <option key={m} value={m}>{m === 'All' ? 'All missions' : m}</option>)}
          </select>
          {canWatchFilter && <button type="button" className="stamp" onClick={watchCurrentFilter}><span>+ Notify for this filter</span></button>}
        </div>
        <ul className="timer-list fissures-grid">
          {fissures.map(fissure => {
            const matched = alertSettings.fissuresEnabled ? matchingRulesForFissure(alertSettings.fissureRules, fissure) : []
            return <li key={fissure.node + fissure.tier + fissure.ends} className={matched.length > 0 ? 'invasion-notable' : undefined}>
              <span className={`fissure-tier tier-${fissure.tier.toLowerCase()}`}>{fissure.tier}</span>
              <span>
                <b>
                  {fissure.mission}
                  {matched.length > 0 && <em className="weekly-auto">Alert</em>}
                </b>
                <small>{fissure.node} · {fissure.enemy}</small>
              </span>
              <span className="timer-left">{countdown(fissure.ends - now)}</span>
            </li>
          })}
          {fissures.length === 0 && <li className="timers-note">None matching right now.</li>}
        </ul>
      </div>}

      {(world.sortie || world.archon_hunt) && <div className="timers-top-grid">
        {world.sortie && <div className="world-panel">
          <div className="world-panel-head">
            <h3 className="timers-head">Sortie · {world.sortie.boss}</h3>
            {world.sortie.ends > now && <small>{countdown(world.sortie.ends - now)}</small>}
          </div>
          <ol className="timer-list sortie-list">
            {world.sortie.missions.map((m, index) => <li key={`${m.node}-${index}`}>
              <span className="sortie-step">{index + 1}</span>
              <span>
                <b>{m.mission}</b>
                <small>{m.node}{m.modifier ? ` · ${m.modifier}` : ''}</small>
              </span>
            </li>)}
          </ol>
        </div>}
        {world.archon_hunt && <div className="world-panel">
          <div className="world-panel-head">
            <h3 className="timers-head">Archon Hunt · {world.archon_hunt.boss}</h3>
            {world.archon_hunt.ends > now && <small>{countdown(world.archon_hunt.ends - now)}</small>}
          </div>
          <ol className="timer-list sortie-list">
            {world.archon_hunt.missions.map((m, index) => <li key={`${m.node}-${index}`}>
              <span className="sortie-step">{index + 1}</span>
              <span>
                <b>{m.mission}</b>
                <small>{m.node}</small>
              </span>
            </li>)}
          </ol>
        </div>}
      </div>}

      {invasions.length > 0 && <div className="world-panel">
        <div className="world-panel-head">
          <h3 className="timers-head">Invasions</h3>
          <small>{invasions.length} active</small>
        </div>
        <ul className="timer-list invasions-grid">
          {invasions.map(inv => <li key={inv.id} className={`invasion-card${inv.notable ? ' invasion-notable' : ''}`}>
            <div className="invasion-top">
              <span>
                <b>
                  {[inv.attacker_reward, inv.defender_reward].filter(Boolean).join(' vs ')}
                  {inv.notable && <em className="nw-tag elite">Notable</em>}
                </b>
                <small>{inv.node} · {inv.vs_infestation ? `${inv.defending_faction} vs Infestation` : `${inv.attacking_faction} vs ${inv.defending_faction}`}</small>
              </span>
              <span className="timer-left">{Math.round(inv.completion)}%</span>
            </div>
            <div className="invasion-bar"><span style={{ width: `${Math.max(2, Math.min(100, inv.completion))}%` }}/></div>
          </li>)}
        </ul>
      </div>}
    </div>}

    {world && tab === 'fissures' && <div className="timers-block">
      <div className="fissures-toolbar">
        <div className="fissures-filter-row">
          <div className="timers-tabs small" role="group" aria-label="Fissure type">
            {([['normal', 'Normal'], ['steel', 'Steel Path'], ['storm', 'Void Storms']] as const).map(([value, label]) =>
              <button type="button" key={value} aria-pressed={kind === value} onClick={() => setKind(value)}>{label}</button>)}
          </div>
          <div className="timers-tabs small" role="group" aria-label="Fissure tier">
            {(['All', ...FISSURE_TIERS] as const).map(tier =>
              <button type="button" key={tier} aria-pressed={tierFilter === tier} onClick={() => setTierFilter(tier)}>{tier}</button>)}
          </div>
          <span className="fissures-count">{fissures.length} {fissures.length === 1 ? 'fissure' : 'fissures'}</span>
        </div>
        <div className="fissures-search-row">
          <input
            type="search"
            value={fissureSearch}
            onChange={event => setFissureSearch(event.target.value)}
            placeholder="Filter by planet, node, or enemy (e.g. Kuva, Zariman, Lua)"
            aria-label="Filter fissures"
          />
          <select value={effectiveMission} onChange={event => setMissionFilter(event.target.value)} aria-label="Mission type">
            {fissureMissions.map(m => <option key={m} value={m}>{m === 'All' ? 'All missions' : m}</option>)}
          </select>
          {canWatchFilter && <button type="button" className="stamp" onClick={watchCurrentFilter}><span>+ Notify for this filter</span></button>}
        </div>
      </div>
      <ul className="timer-list fissures-grid">
        {fissures.map(fissure => {
          const matched = alertSettings.fissuresEnabled ? matchingRulesForFissure(alertSettings.fissureRules, fissure) : []
          return <li key={fissure.node + fissure.tier + fissure.ends} className={matched.length > 0 ? 'invasion-notable' : undefined}>
            <span className={`fissure-tier tier-${fissure.tier.toLowerCase()}`}>{fissure.tier}</span>
            <span>
              <b>
                {fissure.mission}
                {matched.length > 0 && <em className="weekly-auto">Alert</em>}
              </b>
              <small>{fissure.node} · {fissure.enemy}</small>
            </span>
            <span className="timer-left">{countdown(fissure.ends - now)}</span>
          </li>
        })}
        {fissures.length === 0 && <li className="timers-note">None matching right now.</li>}
      </ul>
    </div>}

    {/* Kept mounted so standalone badge stays current and the list rolls over at the reset. */}
    <div hidden={tab !== 'weekly'}>
      <WeeklyChecklist
        resets={world?.resets ?? []}
        baro={baroHere ? baro : null}
        now={now}
        weeklyAuto={world?.weekly_auto ?? null}
        nightwaveActs={world?.nightwave_acts ?? []}
        onProgress={onWeeklyProgress}
      />
    </div>
    <p className="timers-note">Timers from warframestat.us</p>
  </section>
}
