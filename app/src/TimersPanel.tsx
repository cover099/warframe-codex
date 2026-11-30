import { useCallback, useEffect, useRef, useState } from 'react'
import { getArbitrations, getWorldTimers, type Arbitration, type WorldTimers } from './backend'
import BaroStockPanel, { type BaroTrader } from './BaroStockPanel'
import WeeklyChecklist from './WeeklyChecklist'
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

type Tab = 'timers' | 'fissures' | 'weekly'
type FissureKind = 'normal' | 'steel' | 'storm'

interface Props {
  /** When the inventory was last synced: a new value refetches, so the weekly ticks follow it. */
  syncedAt?: number | null
}

/** Dedicated World Timers, Fissures, Baro stock, Weekly Checklist and Nightwave page. */
export default function TimersPanel({ syncedAt = null }: Props = {}) {
  const [world, setWorld] = useState<WorldTimers | null>(null)
  const [arbys, setArbys] = useState<Arbitration[]>([])
  const [error, setError] = useState<string | null>(null)
  const [tab, setTab] = useState<Tab>('timers')
  const [kind, setKind] = useState<FissureKind>('normal')
  const [now, setNow] = useState(() => Date.now() / 1000)
  const [baroOpen, setBaroOpen] = useState(false)
  const [weekly, setWeekly] = useState({ done: 0, total: 0 })
  const onWeeklyProgress = useCallback((done: number, total: number) => setWeekly({ done, total }), [])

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
  const fissures = (world?.fissures ?? []).filter(fissure => fissure.ends > now && (
    kind === 'storm' ? fissure.storm : kind === 'steel' ? fissure.hard && !fissure.storm : !fissure.hard && !fissure.storm))

  return <section className="page timers-page" aria-label="Timers and events">
    <div className="timers-header">
      <div className="mark-head">
        <h1>Timers &amp; Weekly</h1>
        <p className="prose">World cycles, resets, fissures, Baro Ki&apos;Teer stock, weekly checklist and Nightwave acts.</p>
      </div>
      <div className="timers-tabs" role="group" aria-label="Panel">
        <button type="button" aria-pressed={tab === 'timers'} onClick={() => setTab('timers')}>Timers &amp; events</button>
        <button type="button" aria-pressed={tab === 'fissures'} onClick={() => setTab('fissures')}>Fissures</button>
        <button type="button" aria-pressed={tab === 'weekly'} onClick={() => setTab('weekly')}>
          Weekly{weekly.total > 0 && <span className="weekly-badge">{` ${weekly.done}/${weekly.total}`}</span>}
        </button>
      </div>
    </div>
    {error && !world && <p className="timers-note">{error}</p>}
    {!world && !error && <p className="timers-note">Loading timers…</p>}

    {world && tab === 'timers' && showStock && baro && <BaroStockPanel trader={baro} onClose={() => setBaroOpen(false)} />}

    {world && tab === 'timers' && !showStock && <div className="timers-sections">
      <div className="timers-top-grid">
        <div className="timers-block">
          <h3 className="timers-head">Traders</h3>
          <div className="timers-pair">
            {world.varzia && world.varzia.leaves > now && <div className="timer-card">
              <b>Prime Resurgence</b>
              <small>{world.varzia.name}, ends in {countdown(world.varzia.leaves - now)}</small>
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
          {(current || next) && <>
            <h3 className="timers-head">Arbitrations</h3>
            <div className="timers-pair">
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
          </>}
        </div>

        <div className="timers-block">
          <h3 className="timers-head">Resets</h3>
          <ul className="timer-list">
            {world.resets.filter(reset => reset.ends > now).map(reset => <li key={reset.name}>
              <span><b>{reset.name}</b>{reset.detail && <small>{reset.detail}</small>}</span>
              <span className="timer-left">{countdown(reset.ends - now)}</span>
            </li>)}
          </ul>
        </div>
      </div>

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
    </div>}

    {world && tab === 'fissures' && <div className="timers-block">
      <div className="timers-tabs small" role="group" aria-label="Fissure type">
        {([['normal', 'Normal'], ['steel', 'Steel Path'], ['storm', 'Void Storms']] as const).map(([value, label]) =>
          <button type="button" key={value} aria-pressed={kind === value} onClick={() => setKind(value)}>{label}</button>)}
      </div>
      <ul className="timer-list fissures-grid">
        {fissures.map(fissure => <li key={fissure.node + fissure.tier + fissure.ends}>
          <span className={`fissure-tier tier-${fissure.tier.toLowerCase()}`}>{fissure.tier}</span>
          <span><b>{fissure.mission}</b><small>{fissure.node} · {fissure.enemy}</small></span>
          <span className="timer-left">{countdown(fissure.ends - now)}</span>
        </li>)}
        {fissures.length === 0 && <li className="timers-note">None right now.</li>}
      </ul>
    </div>}
    {/* Kept mounted so the tab's badge stays current and the list rolls over at the reset. */}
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
