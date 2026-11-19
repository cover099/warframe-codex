import { useEffect, useMemo, useState } from 'react'
import { getArbitrations, type Arbitration, type ArbysView } from './backend'
import { useAlertSettings } from './ArbyAlerts'

type TierFilter = 'all' | 'sa' | 'sb'
const GOOD: Record<TierFilter, string[] | null> = { all: null, sa: ['S', 'A'], sb: ['S', 'A', 'B'] }

function clock(seconds: number) {
  const s = Math.max(0, Math.floor(seconds))
  const h = Math.floor(s / 3600)
  const m = Math.floor((s % 3600) / 60)
  return h ? `${h}h ${m}m` : `${m}m ${s % 60}s`
}

function when(unix: number) {
  const date = new Date(unix * 1000)
  const today = new Date()
  const day = date.toDateString() === today.toDateString() ? 'Today' : date.toLocaleDateString(undefined, { weekday: 'short' })
  return `${day} ${date.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })}`
}

function Tier({ tier }: { tier: string | null }) {
  return <span className={`arby-tier tier-${(tier ?? 'none').toLowerCase()}`} title={tier ? `${tier} tier` : 'Unrated'}>{tier ?? '–'}</span>
}

export default function ArbysPage() {
  const [data, setData] = useState<ArbysView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [filter, setFilter] = useState<TierFilter>('all')
  const [now, setNow] = useState(() => Date.now() / 1000)
  const [alerts, saveAlerts] = useAlertSettings()
  const toggleFavourite = (name: string) => saveAlerts({ ...alerts, favourites: alerts.favourites.includes(name) ? alerts.favourites.filter(entry => entry !== name) : [...alerts.favourites, name] })

  useEffect(() => {
    let active = true
    const load = () => {
      Promise.resolve()
        .then(() => getArbitrations(48))
        .then(next => { if (active) { setData(next); setError(null) } })
        .catch(reason => { if (active) setError(String(reason)) })
    }
    load()
    const reload = setInterval(load, 60_000)
    const tick = setInterval(() => setNow(Date.now() / 1000), 1000)
    return () => { active = false; clearInterval(reload); clearInterval(tick) }
  }, [])

  const current = data?.arbitrations.find(arby => arby.start <= now && arby.end > now) ?? null
  const upcoming = useMemo(() => (data?.arbitrations ?? [])
    .filter(arby => arby.start > now)
    .filter(arby => { const good = GOOD[filter]; return !good || (arby.tier !== null && good.includes(arby.tier)) }), [data, now, filter])
  const upNext = (data?.arbitrations ?? []).find(arby => arby.start > now) ?? null
  const nextGood = (data?.arbitrations ?? []).find(arby => arby.start > now && (arby.tier === 'S' || arby.tier === 'A'))

  return <section className="page" aria-labelledby="arbys-title">
    <div className="mark-head">
      <h1 id="arbys-title" className="mark">Arbitrations</h1>
      <p className="prose">The arbitration running now and the next two days of them, each rated by how good a node it is to farm.</p>
    </div>
    {error && <p className="error-banner" role="alert">{error}</p>}
    {!data
      ? !error && <p className="prose">Loading arbitrations…</p>
      : <div className="register">
        <div className="arby-cards">
          {current && <ArbyCard label="Current" arby={current} timeLabel="Time left to enter" seconds={current.end - now} progress={(now - current.start) / (current.end - current.start)}/>}
          {upNext && <ArbyCard label="Up next" arby={upNext} timeLabel={`Starts at ${when(upNext.start).replace('Today ', '')}`} seconds={upNext.start - now}/>}
          {nextGood
            ? <ArbyCard label="Next S/A tier" arby={nextGood} timeLabel={`Starts ${when(nextGood.start)}`} seconds={nextGood.start - now} highlight/>
            : <div className="arby-card highlight"><small>Next S/A tier</small><h2>None in two days</h2></div>}
        </div>
        <h2 className="arby-heading">Next two days</h2>
        <div className="register-controls">
          <div className="tally" role="group" aria-label="Tiers">
            {([['all', 'All'], ['sa', 'S–A'], ['sb', 'S–B']] as const).map(([value, label]) => <button type="button" key={value} aria-pressed={filter === value} onClick={() => setFilter(value)}>{label}</button>)}
          </div>
        </div>
        <ul className="arby-list" aria-label="Upcoming arbitrations">
          {upcoming.map(arby => <li key={arby.start}>
            <span className="arby-when">{when(arby.start)}</span>
            <Tier tier={arby.tier}/>
            <span className="arby-node"><b>{arby.name}</b> <small>{arby.planet}</small></span>
            <span>{arby.mission}</span>
            <span className="arby-faction">{arby.faction}</span>
            <span className="arby-in">in {clock(arby.start - now)}</span>
            <button type="button" className="af-star" aria-pressed={alerts.favourites.includes(arby.name)} aria-label={`Favourite ${arby.name}`} onClick={() => toggleFavourite(arby.name)}>{alerts.favourites.includes(arby.name) ? '★' : '☆'}</button>
          </li>)}
        </ul>
        {upcoming.length === 0 && <p className="prose">None in the next two days at these tiers.</p>}
        <p className="book-note">Schedule and tiers from browse.wf; tiers credited there to the Arbitration Goons.</p>
      </div>}
  </section>
}

function ArbyCard({ label, arby, timeLabel, seconds, progress, highlight }: { label: string; arby: Arbitration; timeLabel: string; seconds: number; progress?: number; highlight?: boolean }) {
  return <div className={highlight ? 'arby-card highlight' : 'arby-card'}>
    <div className="arby-card-head"><small>{label}</small><Tier tier={arby.tier}/></div>
    <h2>{arby.mission}</h2>
    <p>{arby.name}, {arby.planet}</p>
    <p className="arby-faction">{arby.faction}</p>
    <div className="arby-card-time"><small>{timeLabel}</small><b>{seconds > 0 ? clock(seconds) : 'now'}</b></div>
    {progress !== undefined && <div className="arby-progress"><span style={{ width: `${Math.min(100, Math.max(0, progress * 100))}%` }}/></div>}
  </div>
}
