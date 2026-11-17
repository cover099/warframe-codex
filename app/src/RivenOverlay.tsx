import { useEffect, useState } from 'react'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getRivenCycle, type CycleCard, type CycleReading } from './backend'
import { gradeClass } from './rivenFormat'

/** Over the cycle screen: each stat's roll, for the riven you have and the one just rolled. */
export default function RivenOverlay() {
  const [reading, setReading] = useState<CycleReading | null>(null)
  useEffect(() => {
    document.documentElement.classList.add('overlay-mode')
    let active = true
    let unlisten: UnlistenFn | undefined
    const refresh = () => { void getRivenCycle().then(next => { if (active) setReading(next) }).catch(() => {}) }
    refresh()
    void listen('riven-cycle', refresh).then(stop => { if (active) unlisten = stop; else stop() })
    return () => { active = false; unlisten?.() }
  }, [])
  if (!reading) return null
  return <div className="riven-overlay">
    {reading.advice && <div className={reading.advice.done ? 'riven-advice done' : 'riven-advice'}>
      <strong>{reading.advice.steps.join('  →  ')}</strong>
      {reading.goal && <small>Goal: {reading.goal}</small>}
    </div>}
    {reading.current && <Card label="Current" card={reading.current}/>}
    <Card label="Rolled" card={reading.rolled}/>
    {reading.rank === null && <p className="riven-overlay-note">Riven not synced yet: graded at rank 8.</p>}
  </div>
}

/** Average roll of the positives, and how bad the negative is. */
function summary(card: CycleCard) {
  const positives = card.stats.filter(stat => stat.known && !stat.curse)
  const average = positives.length ? positives.reduce((sum, stat) => sum + stat.roll, 0) / positives.length : 0
  return `avg ${Math.round(average)}%`
}

function Card({ label, card }: { label: string; card: CycleCard }) {
  return <section className="riven-overlay-card">
    <h2>{label} <small>{card.title}</small> <em>{summary(card)}</em></h2>
    <ul>
      {card.stats.map((stat, index) => <li key={index} className={stat.curse ? 'curse' : undefined}>
        <span className="riven-overlay-value">{stat.shown}</span>
        <span className="riven-overlay-label">{stat.label}</span>
        {stat.known
          ? <><b>{Math.round(stat.roll)}%</b><span className={`riven-grade ${gradeClass(stat.grade)}`}>{stat.grade}</span></>
          : <b>?</b>}
      </li>)}
    </ul>
  </section>
}
