import { useEffect, useState } from 'react'
import { getPreferences, notifyDesktop, setChatNotifications, setChatNotificationSound, type WorldFissure } from './backend'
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

interface Props {
  fissures: WorldFissure[]
  now: number
}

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

export default function WorldAlertsPanel({ fissures, now }: Props) {
  const [settings, save] = useWorldAlertSettings()
  const [chatNotify, setChatNotify] = useState(true)
  const [chatSound, setChatSound] = useState(true)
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
    return () => { active = false }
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

  const liveFissures = fissures.filter(f => f.ends > now)
  const enabledRules = settings.fissureRules.filter(r => r.enabled)
  const matchingNow = settings.fissuresEnabled
    ? liveFissures.filter(f => enabledRules.some(rule => matchesFissureRule(rule, f)))
    : []

  function addCustomRule() {
    const nextRule: FissureRule = {
      id: makeRuleId(),
      mode,
      tier,
      mission,
      nodeQuery: nodeQuery.trim(),
      enabled: true,
    }
    save({
      ...settings,
      fissuresEnabled: true,
      fissureRules: [...settings.fissureRules, nextRule],
    })
    setNodeQuery('')
  }

  function addPreset(preset: Omit<FissureRule, 'id' | 'enabled'>) {
    const exists = settings.fissureRules.some(
      r => r.mode === preset.mode && r.tier === preset.tier && r.mission === preset.mission && r.nodeQuery.toLowerCase() === preset.nodeQuery.toLowerCase(),
    )
    if (exists) {
      save({
        ...settings,
        fissuresEnabled: true,
        fissureRules: settings.fissureRules.map(r =>
          r.mode === preset.mode && r.tier === preset.tier && r.mission === preset.mission && r.nodeQuery.toLowerCase() === preset.nodeQuery.toLowerCase()
            ? { ...r, enabled: true }
            : r,
        ),
      })
      return
    }
    save({
      ...settings,
      fissuresEnabled: true,
      fissureRules: [...settings.fissureRules, { ...preset, id: makeRuleId(), enabled: true }],
    })
  }

  function toggleRule(id: string) {
    save({
      ...settings,
      fissureRules: settings.fissureRules.map(r => r.id === id ? { ...r, enabled: !r.enabled } : r),
    })
  }

  function removeRule(id: string) {
    save({
      ...settings,
      fissureRules: settings.fissureRules.filter(r => r.id !== id),
    })
  }

  return <div className="world-alerts">
    <p className="prose">Desktop notifications run in the background while Warframe Codex is open, even when minimized to the tray.</p>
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
      <button type="button" className={settings.baro ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={settings.baro} onClick={() => save({ ...settings, baro: !settings.baro })}>
        <small>Baro Ki&apos;Teer</small>
        <b>{settings.baro ? 'On' : 'Off'}</b>
        <small>Notify when Baro arrives</small>
      </button>
      <button type="button" className={settings.alerts ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={settings.alerts} onClick={() => save({ ...settings, alerts: !settings.alerts })}>
        <small>Special alerts</small>
        <b>{settings.alerts ? 'On' : 'Off'}</b>
        <small>Gift of the Lotus &amp; alerts</small>
      </button>
      <button type="button" className={settings.notableInvasions ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={settings.notableInvasions} onClick={() => save({ ...settings, notableInvasions: !settings.notableInvasions })}>
        <small>Notable invasions</small>
        <b>{settings.notableInvasions ? 'On' : 'Off'}</b>
        <small>Catalyst, Reactor, Forma, Exilus</small>
      </button>
      <button type="button" className={settings.fissuresEnabled ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={settings.fissuresEnabled} onClick={() => save({ ...settings, fissuresEnabled: !settings.fissuresEnabled })}>
        <small>Fissure alerts</small>
        <b>{settings.fissuresEnabled ? 'On' : 'Off'}</b>
        <small>{enabledRules.length} active {enabledRules.length === 1 ? 'rule' : 'rules'}</small>
      </button>
      <button type="button" className="af-tile af-pick" onClick={() => { void notifyDesktop('Warframe Codex', 'Notifications and whisper chime are working.', chatSound).catch(() => {}) }}>
        <small>Check it works</small>
        <b>Test</b>
        <small>Send a notification{chatSound ? ' + chime' : ''} now</small>
      </button>
    </div>

    <div className="timers-block">
      <h3 className="timers-head">Fissure alert rules</h3>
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

      {settings.fissureRules.length === 0
        ? <p className="timers-note">No fissure alert rules yet. Click a preset above or add a custom rule.</p>
        : <ul className="weekly-list">
          {settings.fissureRules.map(rule => {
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

    {settings.fissuresEnabled && enabledRules.length > 0 && <div className="timers-block">
      <h3 className="timers-head">Live fissures matching your rules</h3>
      {matchingNow.length === 0
        ? <p className="timers-note">None active right now — you&apos;ll be notified as soon as one opens.</p>
        : <ul className="timer-list fissures-grid">
          {matchingNow.map(f => {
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
  </div>
}
