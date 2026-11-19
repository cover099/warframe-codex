import { useEffect, useState } from 'react'
import { getArbitrations, notifyDesktop, type Arbitration } from './backend'

export interface AlertSettings { enabled: boolean; tiers: string[]; favourites: string[]; lead: number }
const KEY = 'tennoscope.arbyAlerts'
const SENT_KEY = 'tennoscope.arbyAlertsSent'
const DEFAULTS: AlertSettings = { enabled: false, tiers: ['S', 'A'], favourites: [], lead: 5 }

export function readAlerts(): AlertSettings {
  try { return { ...DEFAULTS, ...(JSON.parse(localStorage.getItem(KEY) ?? '{}') as Partial<AlertSettings>) } } catch { return DEFAULTS }
}
export function writeAlerts(settings: AlertSettings) {
  try { localStorage.setItem(KEY, JSON.stringify(settings)) } catch { /* not remembered */ }
  window.dispatchEvent(new Event('arby-alerts'))
}
/** The settings, kept in step with every other place that changes them. */
export function useAlertSettings(): [AlertSettings, (next: AlertSettings) => void] {
  const [settings, setSettings] = useState(readAlerts)
  useEffect(() => {
    const sync = () => setSettings(readAlerts())
    window.addEventListener('arby-alerts', sync)
    return () => window.removeEventListener('arby-alerts', sync)
  }, [])
  return [settings, writeAlerts]
}

export function wanted(settings: AlertSettings, arby: Arbitration) {
  return settings.favourites.includes(arby.name) || (arby.tier !== null && settings.tiers.includes(arby.tier))
}

/** Runs in the background: a desktop notification a few minutes before a wanted arbitration. */
export function useArbyAlerts() {
  useEffect(() => {
    let active = true
    const check = () => {
      const settings = readAlerts()
      if (!settings.enabled) return
      Promise.resolve().then(() => getArbitrations(2)).then(view => {
        if (!active) return
        const now = Date.now() / 1000
        let sent: number[] = []
        try { sent = JSON.parse(localStorage.getItem(SENT_KEY) ?? '[]') as number[] } catch { /* none yet */ }
        for (const arby of view.arbitrations) {
          const until = arby.start - now
          if (until < -60 || until > settings.lead * 60 || sent.includes(arby.start) || !wanted(settings, arby)) continue
          sent.push(arby.start)
          const when = until > 60 ? `starts in ${Math.round(until / 60)} min` : 'starting now'
          void notifyDesktop(`${arby.tier ? `${arby.tier}-tier ` : ''}arbitration ${when}`, `${arby.mission} on ${arby.name}, ${arby.planet} (${arby.faction})`).catch(() => {})
        }
        try { localStorage.setItem(SENT_KEY, JSON.stringify(sent.filter(start => start > now - 86400))) } catch { /* fine */ }
      }).catch(() => {})
    }
    check()
    const id = setInterval(check, 30_000)
    return () => { active = false; clearInterval(id) }
  }, [])
}

/** Alerts & favourites: which arbitrations to be told about, and how early. */
export default function ArbyAlertsPage() {
  const [settings, save] = useAlertSettings()
  const [upcoming, setUpcoming] = useState<Arbitration[]>([])
  useEffect(() => {
    let active = true
    Promise.resolve().then(() => getArbitrations(48)).then(view => { if (active) setUpcoming(view.arbitrations) }).catch(() => {})
    return () => { active = false }
  }, [])
  const now = Date.now() / 1000
  const matches = upcoming.filter(arby => arby.start > now && wanted(settings, arby)).slice(0, 8)
  const toggleTier = (tier: string) => save({ ...settings, tiers: settings.tiers.includes(tier) ? settings.tiers.filter(t => t !== tier) : [...settings.tiers, tier] })

  return <section className="page" aria-labelledby="alerts-title">
    <div className="mark-head">
      <h1 id="alerts-title" className="mark">Alerts &amp; favourites</h1>
      <p className="prose">Get a desktop notification before a good arbitration starts. Star nodes on the Schedule page to add favourites. Alerts work while the app is open, even minimised.</p>
    </div>
    <div className="af-tiles">
      <button type="button" className={settings.enabled ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={settings.enabled} onClick={() => save({ ...settings, enabled: !settings.enabled })}>
        <small>Notifications</small><b>{settings.enabled ? 'On' : 'Off'}</b><small>Click to turn {settings.enabled ? 'off' : 'on'}</small>
      </button>
      <div className="af-tile"><small>Notify me</small>
        <select value={settings.lead} onChange={event => save({ ...settings, lead: Number(event.target.value) })} aria-label="Minutes before">
          {[0, 2, 5, 10, 15, 30].map(minutes => <option key={minutes} value={minutes}>{minutes === 0 ? 'when it starts' : `${minutes} minutes before`}</option>)}
        </select>
      </div>
      <div className="af-tile"><small>Any node at these tiers</small>
        <div className="tally" role="group" aria-label="Tiers">
          {['S', 'A', 'B', 'C', 'D'].map(tier => <button type="button" key={tier} aria-pressed={settings.tiers.includes(tier)} onClick={() => toggleTier(tier)}>{tier}</button>)}
        </div>
      </div>
      <button type="button" className="af-tile af-pick" onClick={() => { void notifyDesktop('Test alert', 'Arbitration alerts are working.').catch(() => {}) }}>
        <small>Check it works</small><b>Test</b><small>Sends a notification now</small>
      </button>
    </div>
    <h2 className="arby-heading">Favourite nodes</h2>
    {settings.favourites.length === 0
      ? <p className="prose">None yet. Star a node on the Schedule page.</p>
      : <ul className="timer-list">
        {settings.favourites.map(name => <li key={name}>
          <span><b>{name}</b></span>
          <button type="button" className="af-star" aria-pressed="true" aria-label={`Remove ${name}`} onClick={() => save({ ...settings, favourites: settings.favourites.filter(entry => entry !== name) })}>★</button>
        </li>)}
      </ul>}
    <h2 className="arby-heading">Coming up that you'd be told about</h2>
    {matches.length === 0
      ? <p className="prose">None in the next two days.</p>
      : <ul className="arby-list">
        {matches.map(arby => <li key={arby.start}>
          <span className="arby-when">{new Date(arby.start * 1000).toLocaleString(undefined, { weekday: 'short', hour: '2-digit', minute: '2-digit' })}</span>
          <span className={`arby-tier tier-${(arby.tier ?? 'none').toLowerCase()}`}>{arby.tier ?? '–'}</span>
          <span className="arby-node"><b>{arby.name}</b> <small>{arby.planet}</small></span>
          <span>{arby.mission}</span>
          <span className="arby-faction">{arby.faction}</span>
          <span className="arby-in">{settings.favourites.includes(arby.name) ? '★ favourite' : ''}</span>
        </li>)}
      </ul>}
  </section>
}
