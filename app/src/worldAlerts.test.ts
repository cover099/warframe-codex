import { describe, expect, it } from 'vitest'
import type { WorldFissure, WorldTimers } from './backend'
import { evaluateWorldNotifications, matchesFissureRule, type FissureRule, type WorldAlertSettings } from './worldAlerts'

const NOW = 1_800_000_000

const cascadeSp: WorldFissure = {
  node: 'Tuvul Commons (Zariman)',
  mission: 'Void Cascade',
  enemy: 'Grineer',
  tier: 'Omnia',
  tier_num: 6,
  ends: NOW + 3600,
  storm: false,
  hard: true,
}

const kuvaDisruption: WorldFissure = {
  node: 'Tamu (Kuva Fortress)',
  mission: 'Disruption',
  enemy: 'Grineer',
  tier: 'Axi',
  tier_num: 4,
  ends: NOW + 3600,
  storm: false,
  hard: false,
}

describe('fissure alert rules', () => {
  it('matches Steel Path Omnia Void Cascade and ignores normal fissures', () => {
    const rule: FissureRule = {
      id: 'r1',
      mode: 'steel',
      tier: 'Omnia',
      mission: 'Void Cascade',
      nodeQuery: '',
      enabled: true,
    }
    expect(matchesFissureRule(rule, cascadeSp)).toBe(true)
    expect(matchesFissureRule(rule, { ...cascadeSp, hard: false })).toBe(false)
    expect(matchesFissureRule(rule, kuvaDisruption)).toBe(false)
  })

  it('matches Kuva Disruption by location keyword + mission', () => {
    const rule: FissureRule = {
      id: 'r2',
      mode: 'any',
      tier: 'any',
      mission: 'Disruption',
      nodeQuery: 'Kuva',
      enabled: true,
    }
    expect(matchesFissureRule(rule, kuvaDisruption)).toBe(true)
    expect(matchesFissureRule(rule, { ...kuvaDisruption, node: 'Apollo (Lua)' })).toBe(false)
    expect(matchesFissureRule({ ...rule, enabled: false }, kuvaDisruption)).toBe(false)
  })
})

describe('evaluateWorldNotifications', () => {
  it('notifies for Baro arrival, active alerts, notable invasions only, and matching fissures with dedupe', () => {
    const world: WorldTimers = {
      cycles: [],
      baro: { name: "Baro Ki'Teer", location: 'Strata Relay (Earth)', arrives: NOW - 60, leaves: NOW + 3600 },
      varzia: null,
      resets: [],
      fissures: [cascadeSp, kuvaDisruption],
      alerts: [
        { id: 'a1', node: 'E Prime (Earth)', mission: 'Exterminate', faction: 'Grineer', reward: 'Orokin Catalyst Blueprint', ends: NOW + 3600 },
      ],
      invasions: [
        { id: 'i1', node: 'Olympus (Mars)', desc: 'Siege', attacking_faction: 'Grineer', defending_faction: 'Corpus', attacker_reward: 'Orokin Reactor Blueprint', defender_reward: 'Orokin Catalyst Blueprint', vs_infestation: false, completion: 50, notable: true },
        { id: 'i2', node: 'Ares (Mars)', desc: 'Siege', attacking_faction: 'Corpus', defending_faction: 'Grineer', attacker_reward: '3x Fieldron', defender_reward: '3x Detonite', vs_infestation: false, completion: 50, notable: false },
      ],
    }

    const settings: WorldAlertSettings = {
      baro: true,
      alerts: true,
      notableInvasions: true,
      fissuresEnabled: true,
      fissureRules: [
        { id: 'r1', mode: 'steel', tier: 'Omnia', mission: 'Void Cascade', nodeQuery: '', enabled: true },
      ],
    }

    const first = evaluateWorldNotifications(settings, world, NOW, {})
    expect(first.notifications.map(n => n.key)).toEqual([
      `baro:${NOW - 60}`,
      'alert:a1',
      'inv:i1',
      `fissure:${cascadeSp.node}|Omnia|steel|${cascadeSp.ends}`,
    ])

    // Already-sent keys do not fire a second time.
    const sent = Object.fromEntries(first.notifications.map(n => [n.key, n.expires]))
    const second = evaluateWorldNotifications(settings, world, NOW, sent)
    expect(second.notifications).toHaveLength(0)
  })
})
