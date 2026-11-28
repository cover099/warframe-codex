import { useEffect, useState } from 'react'
import { getArbitrations, notifyDesktop, type Arbitration } from './backend'
import { useAlertSettings, wanted } from './arbyAlerts'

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
