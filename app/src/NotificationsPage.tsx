import { useEffect, useState } from 'react'
import {
  getArbitrations,
  getPreferences,
  getWorldTimers,
  notifyDesktop,
  setChatNotifications,
  setChatNotificationSound,
  type Arbitration,
  type WorldFissure,
} from './backend'
import { useAlertSettings, wanted } from './arbyAlerts'
import {
  FISSURE_MISSIONS,
  FISSURE_PRESETS,
  FISSURE_TIERS,
  fissureModeOf,
  formatRuleSummary,
  matchesFissureRule,
  useWorldAlertSettings,
  type FissureMode,
  type FissureRule,
} from './worldAlerts'
import './timers-extras.css'

type Section = 'fissures' | 'arbitrations'

function countdown(seconds: number) {
  const s = Math.max(0, Math.floor(seconds))
  const h = Math.floor(s / 3600)
  const m = Math.floor((s % 3600) / 60)
  if (h) return `${h}h ${m}m`
  return `${m}m ${s % 60}s`
}

function makeRuleId(): string {
  return `rule-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`
}

/** Unified Notifications hub: whispers, world events, fissure rules, and arbitration alerts. */
export default function NotificationsPage() {
  const [worldAlerts, saveWorldAlerts] = useWorldAlertSettings()
  const [arbySettings, saveArbySettings] = useAlertSettings()
  const [chatNotify, setChatNotify] = useState(true)
  const [chatSound, setChatSound] = useState(true)
  const [section, setSection] = useState<Section>('fissures')

  const [fissures, setFissures] = useState<WorldFissure[]>([])
  const [upcomingArbys, setUpcomingArbys] = useState<Arbitration[]>([])
  const [now, setNow] = useState(() => Date.now() / 1000)

  const [mode, setMode] = useState<FissureMode>('any')
  const [tier, setTier] = useState<string>('any')
  const [mission, setMission] = useState<string>('any')
  const [nodeQuery, setNodeQuery] = useState('')

  useEffect(() => {
    let active = true
    Promise.resolve().then(getPreferences)
      .then(prefs => {
        if (!active || !prefs) return
        if (prefs.chat_notifications !== undefined) setChatNotify(prefs.chat_notifications)
        if (prefs.chat_notification_sound !== undefined) setChatSound(prefs.chat_notification_sound)
      })
      .catch(() => {})
    const load = () => {
      Promise.resolve().then(getWorldTimers)
        .then(world => { if (active) setFissures(world.fissures ?? []) })
        .catch(() => {})
      Promise.resolve().then(() => getArbitrations(48))
        .then(view => { if (active) setUpcomingArbys(view.arbitrations) })
        .catch(() => {})
    }
    load()
    const reload = setInterval(load, 120_000)
    const tick = setInterval(() => setNow(Date.now() / 1000), 1000)
    return () => { active = false; clearInterval(reload); clearInterval(tick) }
  }, [])

  function toggleChatNotify() {
    const next = !chatNotify
    setChatNotify(next)
    void Promise.resolve().then(() => setChatNotifications(next))
      .then(prefs => { if (prefs?.chat_notifications !== undefined) setChatNotify(prefs.chat_notifications) })
      .catch(() => setChatNotify(!next))
  }

  function toggleChatSound() {
    const next = !chatSound
    setChatSound(next)
    void Promise.resolve().then(() => setChatNotificationSound(next))
      .then(prefs => { if (prefs?.chat_notification_sound !== undefined) setChatSound(prefs.chat_notification_sound) })
      .catch(() => setChatSound(!next))
  }

  function addCustomRule() {
    const nextRule: FissureRule = {
      id: makeRuleId(),
      mode,
      tier,
      mission,
      nodeQuery: nodeQuery.trim(),
      enabled: true,
    }
    saveWorldAlerts({
      ...worldAlerts,
      fissuresEnabled: true,
      fissureRules: [...worldAlerts.fissureRules, nextRule],
    })
    setNodeQuery('')
  }

  function addPreset(preset: Omit<FissureRule, 'id' | 'enabled'>) {
    const exists = worldAlerts.fissureRules.some(
      r => r.mode === preset.mode && r.tier === preset.tier && r.mission === preset.mission && r.nodeQuery.toLowerCase() === preset.nodeQuery.toLowerCase(),
    )
    if (exists) {
      saveWorldAlerts({
        ...worldAlerts,
        fissuresEnabled: true,
        fissureRules: worldAlerts.fissureRules.map(r =>
          r.mode === preset.mode && r.tier === preset.tier && r.mission === preset.mission && r.nodeQuery.toLowerCase() === preset.nodeQuery.toLowerCase()
            ? { ...r, enabled: true }
            : r,
        ),
      })
      return
    }
    saveWorldAlerts({
      ...worldAlerts,
      fissuresEnabled: true,
      fissureRules: [...worldAlerts.fissureRules, { ...preset, id: makeRuleId(), enabled: true }],
    })
  }

  function toggleRule(id: string) {
    saveWorldAlerts({
      ...worldAlerts,
      fissureRules: worldAlerts.fissureRules.map(r => r.id === id ? { ...r, enabled: !r.enabled } : r),
    })
  }

  function removeRule(id: string) {
    saveWorldAlerts({
      ...worldAlerts,
      fissureRules: worldAlerts.fissureRules.filter(r => r.id !== id),
    })
  }

  const toggleArbyTier = (t: string) =>
    saveArbySettings({
      ...arbySettings,
      tiers: arbySettings.tiers.includes(t) ? arbySettings.tiers.filter(x => x !== t) : [...arbySettings.tiers, t],
    })

  const liveFissures = fissures.filter(f => f.ends > now)
  const enabledRules = worldAlerts.fissureRules.filter(r => r.enabled)
  const matchingFissures = worldAlerts.fissuresEnabled
    ? liveFissures.filter(f => enabledRules.some(rule => matchesFissureRule(rule, f)))
    : []
  const arbyMatches = upcomingArbys.filter(arby => arby.start > now && wanted(arbySettings, arby)).slice(0, 8)

  return <section className="page world-alerts" aria-labelledby="notifications-title">
    <div className="mark-head">
      <h1 id="notifications-title" className="mark">Notifications</h1>
      <p className="prose">Desktop alerts run in the background while Warframe Codex is open, even when minimized to the tray.</p>
    </div>

    <div className="af-tiles">
      <button type="button" className={chatNotify ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={chatNotify} onClick={toggleChatNotify}>
        <small>In-game whispers</small>
        <b>{chatNotify ? 'On' : 'Off'}</b>
        <small>Notify on new whisper tab</small>
      </button>
      <button type="button" className={chatSound ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={chatSound} onClick={toggleChatSound}>
        <small>Whisper sound</small>
        <b>{chatSound ? 'On' : 'Off'}</b>
        <small>Play chime on whispers</small>
      </button>
      <button type="button" className={worldAlerts.baro ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={worldAlerts.baro} onClick={() => saveWorldAlerts({ ...worldAlerts, baro: !worldAlerts.baro })}>
        <small>Baro Ki&apos;Teer</small>
        <b>{worldAlerts.baro ? 'On' : 'Off'}</b>
        <small>Notify when Baro arrives</small>
      </button>
      <button type="button" className={worldAlerts.alerts ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={worldAlerts.alerts} onClick={() => saveWorldAlerts({ ...worldAlerts, alerts: !worldAlerts.alerts })}>
        <small>Special alerts</small>
        <b>{worldAlerts.alerts ? 'On' : 'Off'}</b>
        <small>Gift of the Lotus &amp; alerts</small>
      </button>
      <button type="button" className={worldAlerts.notableInvasions ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={worldAlerts.notableInvasions} onClick={() => saveWorldAlerts({ ...worldAlerts, notableInvasions: !worldAlerts.notableInvasions })}>
        <small>Notable invasions</small>
        <b>{worldAlerts.notableInvasions ? 'On' : 'Off'}</b>
        <small>Catalyst, Reactor, Forma, Exilus</small>
      </button>
      <button type="button" className={worldAlerts.fissuresEnabled ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={worldAlerts.fissuresEnabled} onClick={() => saveWorldAlerts({ ...worldAlerts, fissuresEnabled: !worldAlerts.fissuresEnabled })}>
        <small>Fissure alerts</small>
        <b>{worldAlerts.fissuresEnabled ? 'On' : 'Off'}</b>
        <small>{enabledRules.length} active {enabledRules.length === 1 ? 'rule' : 'rules'}</small>
      </button>
      <button type="button" className={arbySettings.enabled ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={arbySettings.enabled} onClick={() => saveArbySettings({ ...arbySettings, enabled: !arbySettings.enabled })}>
        <small>Arbitration alerts</small>
        <b>{arbySettings.enabled ? 'On' : 'Off'}</b>
        <small>{arbySettings.tiers.length ? `Tiers ${arbySettings.tiers.join('/')}` : 'No tiers'}{arbySettings.favourites.length ? ` · ${arbySettings.favourites.length} ★` : ''}</small>
      </button>
      <button type="button" className="af-tile af-pick" onClick={() => { void notifyDesktop('Warframe Codex', 'Notifications and whisper chime are working.', chatSound).catch(() => {}) }}>
        <small>Check it works</small>
        <b>Test</b>
        <small>Send notification{chatSound ? ' + chime' : ''}</small>
      </button>
    </div>

    <div className="timers-tabs" role="group" aria-label="Notification rules">
      <button type="button" aria-pressed={section === 'fissures'} onClick={() => setSection('fissures')}>
        Fissure rules{enabledRules.length > 0 && <span className="weekly-badge">{` ${enabledRules.length}`}</span>}
      </button>
      <button type="button" aria-pressed={section === 'arbitrations'} onClick={() => setSection('arbitrations')}>
        Arbitration alerts{arbySettings.enabled && <span className="weekly-badge"> On</span>}
      </button>
    </div>

    {section === 'fissures' && <>
      <div className="timers-block">
        <h2 className="timers-head">Fissure alert rules</h2>
        <p className="prose">Pick a preset or build your own rule — for example, Steel Path Omnia Void Cascade or any Kuva Disruption fissure.</p>

        <div className="fissure-presets" aria-label="Quick fissure presets">
          {FISSURE_PRESETS.map(preset => <button
            key={preset.label}
            type="button"
            className="weekly-reset"
            onClick={() => addPreset(preset)}
          >+ {preset.label}</button>)}
        </div>

        <div className="fissure-rule-builder">
          <label>
            <span>Mode</span>
            <select value={mode} onChange={event => setMode(event.target.value as FissureMode)} aria-label="Fissure mode">
              <option value="any">Any mode</option>
              <option value="normal">Normal</option>
              <option value="steel">Steel Path</option>
              <option value="storm">Void Storms</option>
            </select>
          </label>
          <label>
            <span>Tier</span>
            <select value={tier} onChange={event => setTier(event.target.value)} aria-label="Fissure tier">
              <option value="any">Any tier</option>
              {FISSURE_TIERS.map(t => <option key={t} value={t}>{t}</option>)}
            </select>
          </label>
          <label>
            <span>Mission</span>
            <select value={mission} onChange={event => setMission(event.target.value)} aria-label="Fissure mission">
              <option value="any">Any mission</option>
              {FISSURE_MISSIONS.map(m => <option key={m} value={m}>{m}</option>)}
            </select>
          </label>
          <label>
            <span>Planet / node filter</span>
            <input
              type="text"
              value={nodeQuery}
              onChange={event => setNodeQuery(event.target.value)}
              placeholder="e.g. Kuva, Zariman, Lua"
              aria-label="Planet or node filter"
            />
          </label>
          <button type="button" className="stamp" onClick={addCustomRule}><span>Add rule</span></button>
        </div>

        {worldAlerts.fissureRules.length === 0
          ? <p className="timers-note">No fissure alert rules yet. Click a preset above or add a custom rule.</p>
          : <ul className="weekly-list">
            {worldAlerts.fissureRules.map(rule => {
              const liveMatches = liveFissures.filter(f => matchesFissureRule(rule, f)).length
              return <li key={rule.id} className={rule.enabled ? undefined : 'done'}>
                <label>
                  <input type="checkbox" checked={rule.enabled} onChange={() => toggleRule(rule.id)} />
                  <span>
                    <b>{formatRuleSummary(rule)}</b>
                    <small>
                      {rule.mode === 'any' ? 'Any mode' : rule.mode === 'steel' ? 'Steel Path' : rule.mode === 'storm' ? 'Void Storms' : 'Normal'}
                      {' · '}{rule.tier === 'any' ? 'Any tier' : rule.tier}
                      {' · '}{rule.mission === 'any' ? 'Any mission' : rule.mission}
                      {rule.nodeQuery ? ` · "${rule.nodeQuery}"` : ''}
                    </small>
                  </span>
                </label>
                {liveMatches > 0 && <em className="weekly-auto">{liveMatches} live</em>}
                <button type="button" className="weekly-reset" onClick={() => removeRule(rule.id)}>Remove</button>
              </li>
            })}
          </ul>}
      </div>

      {worldAlerts.fissuresEnabled && enabledRules.length > 0 && <div className="timers-block">
        <h2 className="timers-head">Live fissures matching your rules</h2>
        {matchingFissures.length === 0
          ? <p className="timers-note">None active right now — you&apos;ll be notified as soon as one opens.</p>
          : <ul className="timer-list fissures-grid">
            {matchingFissures.map(f => {
              const m = fissureModeOf(f)
              return <li key={`${f.node}|${f.tier}|${m}|${f.ends}`}>
                <span className={`fissure-tier tier-${f.tier.toLowerCase()}`}>{f.tier}</span>
                <span>
                  <b>{f.mission}{m === 'steel' ? ' (SP)' : m === 'storm' ? ' (Storm)' : ''}</b>
                  <small>{f.node} · {f.enemy}</small>
                </span>
                <span className="timer-left">{countdown(f.ends - now)}</span>
              </li>
            })}
          </ul>}
      </div>}
    </>}

    {section === 'arbitrations' && <div className="timers-block">
      <div className="af-tiles">
        <div className="af-tile"><small>Notify me</small>
          <select value={arbySettings.lead} onChange={event => saveArbySettings({ ...arbySettings, lead: Number(event.target.value) })} aria-label="Minutes before">
            {[0, 2, 5, 10, 15, 30].map(minutes => <option key={minutes} value={minutes}>{minutes === 0 ? 'when it starts' : `${minutes} minutes before`}</option>)}
          </select>
        </div>
        <div className="af-tile"><small>Any node at these tiers</small>
          <div className="tally" role="group" aria-label="Tiers">
            {['S', 'A', 'B', 'C', 'D'].map(t => <button type="button" key={t} aria-pressed={arbySettings.tiers.includes(t)} onClick={() => toggleArbyTier(t)}>{t}</button>)}
          </div>
        </div>
      </div>

      <h2 className="arby-heading">Favourite nodes</h2>
      {arbySettings.favourites.length === 0
        ? <p className="prose">None yet. Star a node on the Arbitrations page.</p>
        : <ul className="timer-list">
          {arbySettings.favourites.map(name => <li key={name}>
            <span><b>{name}</b></span>
            <button type="button" className="af-star" aria-pressed="true" aria-label={`Remove ${name}`} onClick={() => saveArbySettings({ ...arbySettings, favourites: arbySettings.favourites.filter(entry => entry !== name) })}>★</button>
          </li>)}
        </ul>}

      <h2 className="arby-heading">Coming up that you&apos;d be told about</h2>
      {arbyMatches.length === 0
        ? <p className="prose">None in the next two days.</p>
        : <ul className="arby-list">
          {arbyMatches.map(arby => <li key={arby.start}>
            <span className="arby-when">{new Date(arby.start * 1000).toLocaleString(undefined, { weekday: 'short', hour: '2-digit', minute: '2-digit' })}</span>
            <span className={`arby-tier tier-${(arby.tier ?? 'none').toLowerCase()}`}>{arby.tier ?? '–'}</span>
            <span className="arby-node"><b>{arby.name}</b> <small>{arby.planet}</small></span>
            <span>{arby.mission}</span>
            <span className="arby-faction">{arby.faction}</span>
            <span className="arby-in">{arbySettings.favourites.includes(arby.name) ? '★ favourite' : ''}</span>
          </li>)}
        </ul>}
    </div>}
  </section>
}
