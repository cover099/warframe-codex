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

function ToggleRow({
  title,
  detail,
  on,
  onToggle,
}: {
  title: string
  detail: string
  on: boolean
  onToggle: () => void
}) {
  return <li className="notify-row">
    <span>
      <b>{title}</b>
      <small>{detail}</small>
    </span>
    <button type="button" className="notify-pill" aria-pressed={on} onClick={onToggle}>
      {on ? 'On' : 'Off'}
    </button>
  </li>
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
    <div className="notify-header">
      <div className="mark-head">
        <h1 id="notifications-title" className="mark">Notifications</h1>
        <p className="prose">Desktop alerts run in the background while Warframe Codex is open, even when minimized to the tray.</p>
      </div>
      <button type="button" className="stamp" onClick={() => { void notifyDesktop('Warframe Codex', 'Notifications and whisper chime are working.', chatSound).catch(() => {}) }}>
        <span>Test notification{chatSound ? ' + chime' : ''}</span>
      </button>
    </div>

    <div className="notify-grid">
      <div className="world-panel">
        <h2 className="timers-head">In-game &amp; World alerts</h2>
        <ul className="notify-list">
          <ToggleRow title="In-game whispers" detail="Notify when a new whisper tab opens in Warframe" on={chatNotify} onToggle={toggleChatNotify} />
          <ToggleRow title="Whisper chime sound" detail="Play an audio chime alongside whisper notifications" on={chatSound} onToggle={toggleChatSound} />
          <ToggleRow title="Baro Ki'Teer arrival" detail="Notify when the Void Trader arrives at a relay" on={worldAlerts.baro} onToggle={() => saveWorldAlerts({ ...worldAlerts, baro: !worldAlerts.baro })} />
          <ToggleRow title="Special alerts" detail="Gift of the Lotus and special limited-time alerts" on={worldAlerts.alerts} onToggle={() => saveWorldAlerts({ ...worldAlerts, alerts: !worldAlerts.alerts })} />
          <ToggleRow title="Notable invasions" detail="Orokin Catalyst, Orokin Reactor, Forma, and Exilus invasions" on={worldAlerts.notableInvasions} onToggle={() => saveWorldAlerts({ ...worldAlerts, notableInvasions: !worldAlerts.notableInvasions })} />
        </ul>
      </div>

      <div className="world-panel">
        <h2 className="timers-head">Activity watchers</h2>
        <ul className="notify-list">
          <ToggleRow
            title="Fissure alerts"
            detail={enabledRules.length ? `${enabledRules.length} active ${enabledRules.length === 1 ? 'rule' : 'rules'} watching live fissures` : 'Add rules below (e.g. Omnia Void Cascade, Kuva Disruption)'}
            on={worldAlerts.fissuresEnabled}
            onToggle={() => saveWorldAlerts({ ...worldAlerts, fissuresEnabled: !worldAlerts.fissuresEnabled })}
          />
          <ToggleRow
            title="Arbitration alerts"
            detail={`${arbySettings.tiers.length ? `Tiers ${arbySettings.tiers.join('/')}` : 'No tiers'}${arbySettings.favourites.length ? ` · ${arbySettings.favourites.length} favourite ${arbySettings.favourites.length === 1 ? 'node' : 'nodes'}` : ''} · ${arbySettings.lead === 0 ? 'at start' : `${arbySettings.lead}m before`}`}
            on={arbySettings.enabled}
            onToggle={() => saveArbySettings({ ...arbySettings, enabled: !arbySettings.enabled })}
          />
        </ul>
        <div className="timers-tabs" role="group" aria-label="Notification rules">
          <button type="button" aria-pressed={section === 'fissures'} onClick={() => setSection('fissures')}>
            Fissure rules{enabledRules.length > 0 && <span className="weekly-badge">{` ${enabledRules.length}`}</span>}
          </button>
          <button type="button" aria-pressed={section === 'arbitrations'} onClick={() => setSection('arbitrations')}>
            Arbitration rules
          </button>
        </div>
      </div>
    </div>

    {section === 'fissures' && <div className="world-panel">
      <div className="world-panel-head">
        <h2 className="timers-head">Fissure alert rules</h2>
        <small>Pick a preset or combine mode, tier, mission, and location</small>
      </div>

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

      {worldAlerts.fissuresEnabled && enabledRules.length > 0 && <div className="timers-block">
        <h3 className="timers-head">Live fissures matching your rules</h3>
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
    </div>}

    {section === 'arbitrations' && <div className="world-panel">
      <div className="timers-top-grid">
        <div className="timers-block">
          <h2 className="timers-head">Trigger settings</h2>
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
        </div>

        <div className="timers-block">
          <h2 className="timers-head">Favourite nodes</h2>
          {arbySettings.favourites.length === 0
            ? <p className="timers-note">None yet. Star a node on the Arbitrations page.</p>
            : <ul className="timer-list">
              {arbySettings.favourites.map(name => <li key={name}>
                <span><b>{name}</b></span>
                <button type="button" className="af-star" aria-pressed="true" aria-label={`Remove ${name}`} onClick={() => saveArbySettings({ ...arbySettings, favourites: arbySettings.favourites.filter(entry => entry !== name) })}>★</button>
              </li>)}
            </ul>}
        </div>
      </div>

      <h3 className="timers-head">Coming up that you&apos;d be told about</h3>
      {arbyMatches.length === 0
        ? <p className="timers-note">None in the next two days.</p>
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
