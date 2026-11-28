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
