import { useEffect, useState } from 'react'
import { getWorldTimers, notifyDesktop, type WorldFissure, type WorldTimers } from './backend'

export type FissureMode = 'any' | 'normal' | 'steel' | 'storm'

export interface FissureRule {
  id: string
  /** Optional friendly name; otherwise auto-formatted from mode/tier/mission/location. */
  label?: string
  mode: FissureMode
  /** 'any' or 'Lith' | 'Meso' | 'Neo' | 'Axi' | 'Requiem' | 'Omnia'. */
  tier: string
  /** 'any' or mission name such as 'Disruption', 'Void Cascade', 'Capture', etc. */
  mission: string
  /** Optional location/node/planet/enemy keywords (e.g. 'Kuva', 'Zariman', 'Lua'). */
  nodeQuery: string
  enabled: boolean
}

export interface WorldAlertSettings {
  baro: boolean
  alerts: boolean
  notableInvasions: boolean
  fissuresEnabled: boolean
  fissureRules: FissureRule[]
}

export const FISSURE_TIERS = ['Lith', 'Meso', 'Neo', 'Axi', 'Requiem', 'Omnia'] as const
export const FISSURE_MISSIONS = [
  'Alchemy',
  'Capture',
  'Defense',
  'Disruption',
  'Excavation',
  'Exterminate',
  'Hijack',
  'Interception',
  'Mobile Defense',
  'Rescue',
  'Sabotage',
  'Skirmish',
  'Spy',
  'Survival',
  'Void Cascade',
  'Void Flood',
  'Volatile',
] as const

export const FISSURE_PRESETS: Array<Omit<FissureRule, 'id' | 'enabled'>> = [
  { label: 'Omnia Void Cascade (Steel Path)', mode: 'steel', tier: 'Omnia', mission: 'Void Cascade', nodeQuery: '' },
  { label: 'Kuva Disruption (Any tier)', mode: 'any', tier: 'any', mission: 'Disruption', nodeQuery: 'Kuva' },
  { label: 'Omnia Alchemy (Steel Path)', mode: 'steel', tier: 'Omnia', mission: 'Alchemy', nodeQuery: '' },
  { label: 'Omnia Survival (Steel Path)', mode: 'steel', tier: 'Omnia', mission: 'Survival', nodeQuery: '' },
  { label: 'Fast Capture (Normal)', mode: 'normal', tier: 'any', mission: 'Capture', nodeQuery: '' },
  { label: 'Fast Exterminate (Normal)', mode: 'normal', tier: 'any', mission: 'Exterminate', nodeQuery: '' },
]

const KEY = 'tennoscope.worldAlerts'
const SENT_KEY = 'tennoscope.worldAlertsSent'
const EVENT = 'world-alerts'

const DEFAULTS: WorldAlertSettings = {
  baro: false,
  alerts: false,
  notableInvasions: false,
  fissuresEnabled: false,
  fissureRules: [],
}

export function readWorldAlerts(): WorldAlertSettings {
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? '{}') as Partial<WorldAlertSettings>
    return {
      ...DEFAULTS,
      ...raw,
      fissureRules: Array.isArray(raw.fissureRules) ? raw.fissureRules : [],
    }
  } catch {
    return DEFAULTS
  }
}

export function writeWorldAlerts(settings: WorldAlertSettings) {
  try { localStorage.setItem(KEY, JSON.stringify(settings)) } catch { /* not remembered */ }
  window.dispatchEvent(new Event(EVENT))
}

export function useWorldAlertSettings(): [WorldAlertSettings, (next: WorldAlertSettings) => void] {
  const [settings, setSettings] = useState(readWorldAlerts)
  useEffect(() => {
    const sync = () => setSettings(readWorldAlerts())
    window.addEventListener(EVENT, sync)
    return () => window.removeEventListener(EVENT, sync)
  }, [])
  return [settings, writeWorldAlerts]
}

export function formatRuleSummary(rule: Pick<FissureRule, 'mode' | 'tier' | 'mission' | 'nodeQuery' | 'label'>): string {
  if (rule.label?.trim()) return rule.label.trim()
  const parts: string[] = []
  if (rule.mode === 'steel') parts.push('Steel Path')
  else if (rule.mode === 'storm') parts.push('Void Storm')
  else if (rule.mode === 'normal') parts.push('Normal')
  if (rule.tier !== 'any') parts.push(rule.tier)
  if (rule.nodeQuery.trim()) parts.push(rule.nodeQuery.trim())
  if (rule.mission !== 'any') parts.push(rule.mission)
  return parts.length ? parts.join(' · ') : 'Any fissure'
}

export function fissureModeOf(fissure: WorldFissure): Exclude<FissureMode, 'any'> {
  return fissure.storm ? 'storm' : fissure.hard ? 'steel' : 'normal'
}

export function matchesFissureRule(rule: FissureRule, fissure: WorldFissure): boolean {
  if (!rule.enabled) return false
  if (rule.mode !== 'any' && fissureModeOf(fissure) !== rule.mode) return false
  if (rule.tier !== 'any' && fissure.tier.toLowerCase() !== rule.tier.toLowerCase()) return false
  if (rule.mission !== 'any' && !fissure.mission.toLowerCase().includes(rule.mission.toLowerCase())) return false
  const query = rule.nodeQuery.trim().toLowerCase()
  if (query) {
    const haystack = `${fissure.node} ${fissure.enemy} ${fissure.mission} ${fissure.tier}`.toLowerCase()
    for (const term of query.split(/\s+/)) {
      if (term && !haystack.includes(term)) return false
    }
  }
  return true
}

export function matchingRulesForFissure(rules: FissureRule[], fissure: WorldFissure): FissureRule[] {
  return rules.filter(rule => matchesFissureRule(rule, fissure))
}

export function activeAlertCount(settings: WorldAlertSettings): number {
  let count = 0
  if (settings.baro) count++
  if (settings.alerts) count++
  if (settings.notableInvasions) count++
  if (settings.fissuresEnabled) count += settings.fissureRules.filter(r => r.enabled).length
  return count
}

export function evaluateWorldNotifications(
  settings: WorldAlertSettings,
  world: WorldTimers,
  now: number,
  sent: Record<string, number>,
): { notifications: Array<{ key: string; expires: number; title: string; body: string }> } {
  const notifications: Array<{ key: string; expires: number; title: string; body: string }> = []

  if (settings.baro && world.baro && world.baro.arrives <= now && world.baro.leaves > now) {
    const key = `baro:${world.baro.arrives}`
    if (!(key in sent)) {
      notifications.push({
        key,
        expires: world.baro.leaves,
        title: `${world.baro.name} has arrived`,
        body: `Now at ${world.baro.location}.`,
      })
    }
  }

  if (settings.alerts) {
    for (const alert of world.alerts ?? []) {
      if (alert.ends <= now) continue
      const key = `alert:${alert.id}`
      if (key in sent) continue
      notifications.push({
        key,
        expires: alert.ends,
        title: `Alert: ${alert.reward}`,
        body: `${alert.mission} on ${alert.node} (${alert.faction})`,
      })
    }
  }

  if (settings.notableInvasions) {
    for (const inv of world.invasions ?? []) {
      if (!inv.notable) continue
      const key = `inv:${inv.id}`
      if (key in sent) continue
      const rewards = [inv.attacker_reward, inv.defender_reward].filter(Boolean).join(' vs ')
      notifications.push({
        key,
        expires: now + 7 * 86400,
        title: `Invasion: ${rewards}`,
        body: `${inv.node}${inv.desc ? ` — ${inv.desc}` : ''}`,
      })
    }
  }

  if (settings.fissuresEnabled && settings.fissureRules.some(r => r.enabled)) {
    for (const fissure of world.fissures) {
      if (fissure.ends <= now) continue
      const matched = matchingRulesForFissure(settings.fissureRules, fissure)
      if (!matched.length) continue
      const mode = fissureModeOf(fissure)
      const key = `fissure:${fissure.node}|${fissure.tier}|${mode}|${fissure.ends}`
      if (key in sent) continue
      const modeLabel = mode === 'steel' ? 'Steel Path ' : mode === 'storm' ? 'Void Storm ' : ''
      notifications.push({
        key,
        expires: fissure.ends,
        title: `${modeLabel}${fissure.tier} ${fissure.mission}`,
        body: `${fissure.node} · ${fissure.enemy} (matched: ${formatRuleSummary(matched[0])})`,
      })
    }
  }

  return { notifications }
}

function readSent(): Record<string, number> {
  try {
    const parsed = JSON.parse(localStorage.getItem(SENT_KEY) ?? '{}') as Record<string, number>
    return parsed && typeof parsed === 'object' ? parsed : {}
  } catch {
    return {}
  }
}

function writeSent(sent: Record<string, number>) {
  try { localStorage.setItem(SENT_KEY, JSON.stringify(sent)) } catch { /* fine */ }
}

/** Runs in the background: desktop notifications for Baro, alerts, notable invasions, and matching fissures. */
export function useWorldAlerts() {
  useEffect(() => {
    let active = true
    const check = () => {
      const settings = readWorldAlerts()
      if (activeAlertCount(settings) === 0) return
      Promise.resolve().then(getWorldTimers).then(world => {
        if (!active) return
        const now = Date.now() / 1000
        const sent = readSent()
        const { notifications } = evaluateWorldNotifications(settings, world, now, sent)
        for (const note of notifications) {
          sent[note.key] = note.expires
          void notifyDesktop(note.title, note.body).catch(() => {})
        }
        // Prune expired records so localStorage stays small.
        const pruned: Record<string, number> = {}
        for (const [k, exp] of Object.entries(sent)) {
          if (exp > now - 3600) pruned[k] = exp
        }
        writeSent(pruned)
      }).catch(() => {})
    }
    check()
    const id = setInterval(check, 60_000)
    return () => { active = false; clearInterval(id) }
  }, [])
}
