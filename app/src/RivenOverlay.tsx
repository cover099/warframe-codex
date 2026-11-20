import { useEffect, useState } from 'react'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getRivenCycle, getRivenPrices, type CycleCard, type CycleReading, type RivenPrices } from './backend'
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
  // A chat riven is someone else's, so what it sells for is the question: the weapon's cheapest.
  const [prices, setPrices] = useState<RivenPrices | null>(null)
  const pricePath = reading?.chat ? reading.weapon_path : null
  useEffect(() => {
    setPrices(null)
    if (!pricePath) return
    let active = true
    void getRivenPrices(pricePath).then(next => { if (active) setPrices(next) }).catch(() => {})
    return () => { active = false }
  }, [pricePath])
  if (!reading) return null
  const chat = reading.chat && !reading.current
  const cheapest = prices?.cheapest_ingame[0]?.price ?? prices?.cheapest[0]?.price
  return <div className="riven-overlay">
    {reading.current && <Card label="Current" card={reading.current}/>}
    <Card label={chat ? 'Chat riven' : 'Rolled'} card={reading.rolled}/>
    {chat && <p className="riven-overlay-note">
      {reading.rank !== null ? `Graded at rank ${reading.rank}.` : ''}
      {cheapest !== undefined ? ` Cheapest ${reading.weapon} riven on warframe.market: ${cheapest}p (any rolls).` : ''}
    </p>}
    {!chat && reading.rank === null && <p className="riven-overlay-note">Riven not synced yet: graded at rank 8.</p>}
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
