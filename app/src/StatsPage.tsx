import { useEffect, useState } from 'react'
import { getStats, type DayRecord } from './backend'

type Measure = 'platinum' | 'ducats' | 'endo' | 'credits'
const MEASURES: Array<[Measure, string]> = [['platinum', 'Platinum'], ['ducats', 'Ducats'], ['endo', 'Endo'], ['credits', 'Credits']]

/** Stats: your balances on every day the app synced your inventory. */
export default function StatsPage() {
  const [days, setDays] = useState<DayRecord[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [measure, setMeasure] = useState<Measure>('platinum')

  useEffect(() => {
    let active = true
    Promise.resolve().then(getStats).then(next => { if (active) setDays(next) }).catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [])

  const latest = days?.[days.length - 1]
  const first = days?.[0]
  const change = (key: Measure) => {
    const now = latest?.[key]
    const then = first?.[key]
    return now == null || then == null || days!.length < 2 ? null : now - then
  }

  return <section className="page" aria-labelledby="stats-title">
    <div className="mark-head">
      <h1 id="stats-title" className="mark">Your stats</h1>
      <p className="prose">Your balances, saved once a day whenever the app syncs your inventory. The history starts from the first sync after this page was added.</p>
    </div>
    {error && <p className="error-banner" role="alert">{error}</p>}
    {days && days.length === 0 && <p className="prose">Nothing recorded yet. Refresh your inventory and today's balances will appear here.</p>}
    {days && days.length > 0 && <>
      <div className="af-tiles">
        <div className="af-tile"><small>Days recorded</small><b>{days.length}</b><small>since {first?.day}</small></div>
        {latest?.mastery_rank != null && <div className="af-tile"><small>Mastery rank</small><b>{latest.mastery_rank}</b></div>}
        {MEASURES.map(([key, label]) => {
          const delta = change(key)
          return <button type="button" key={key} className={measure === key ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={measure === key} onClick={() => setMeasure(key)}>
            <small>{label}</small>
            <b>{latest?.[key] == null ? '–' : latest[key]!.toLocaleString()}</b>
            <small>{delta === null ? 'Graph it' : `${delta >= 0 ? '+' : ''}${delta.toLocaleString()} since ${first?.day}`}</small>
          </button>
        })}
      </div>
      <BalanceChart days={days} measure={measure} label={MEASURES.find(([key]) => key === measure)![1]}/>
      <table className="af-table">
        <thead><tr><th>Day</th><th>Platinum</th><th>Ducats</th><th>Endo</th><th>Credits</th><th>MR</th></tr></thead>
        <tbody>
          {[...days].reverse().map(day => <tr key={day.day}>
            <td>{day.day}</td><td>{day.platinum?.toLocaleString() ?? '–'}</td><td>{day.ducats?.toLocaleString() ?? '–'}</td>
            <td>{day.endo?.toLocaleString() ?? '–'}</td><td>{day.credits?.toLocaleString() ?? '–'}</td><td>{day.mastery_rank ?? '–'}</td>
          </tr>)}
        </tbody>
      </table>
    </>}
  </section>
}

/** One balance over time: a 2px line, with a crosshair and value on hover. */
function BalanceChart({ days, measure, label }: { days: DayRecord[]; measure: Measure; label: string }) {
  const [hover, setHover] = useState<number | null>(null)
  const points = days.map((day, index) => ({ index, day: day.day, value: day[measure] })).filter(point => point.value != null) as Array<{ index: number; day: string; value: number }>
  if (points.length < 2) return <div className="af-chart af-chart-empty"><p className="prose">{label}: the graph appears once there are two days recorded.</p></div>
  const W = 800, H = 220, L = 64, R = 16, T = 16, B = 28
  const values = points.map(point => point.value)
  let lo = Math.min(...values), hi = Math.max(...values)
  if (lo === hi) { lo -= 1; hi += 1 }
  const pad = (hi - lo) * 0.08
  lo -= pad; hi += pad
  const x = (i: number) => L + (i / (points.length - 1)) * (W - L - R)
  const y = (v: number) => T + (1 - (v - lo) / (hi - lo)) * (H - T - B)
  const path = points.map((point, i) => `${i ? 'L' : 'M'}${x(i).toFixed(1)},${y(point.value).toFixed(1)}`).join('')
  const ticks = [0, 0.5, 1].map(f => lo + (hi - lo) * f)
  const active = hover === null ? null : points[hover]
  return <figure className="af-chart" aria-label={`${label} over time`}>
    <svg viewBox={`0 0 ${W} ${H}`} width="100%" height="100%" preserveAspectRatio="none"
      onMouseMove={event => {
        const box = event.currentTarget.getBoundingClientRect()
        const px = (event.clientX - box.left) / box.width * W
        setHover(Math.max(0, Math.min(points.length - 1, Math.round((px - L) / (W - L - R) * (points.length - 1)))))
      }}
      onMouseLeave={() => setHover(null)}>
      {ticks.map(tick => <g key={tick}>
        <line x1={L} x2={W - R} y1={y(tick)} y2={y(tick)} stroke="var(--rule)" strokeWidth="1" vectorEffect="non-scaling-stroke"/>
        <text x={L - 8} y={y(tick) + 4} textAnchor="end" fontSize="11" fill="var(--platinum-deep)">{Math.round(tick).toLocaleString()}</text>
      </g>)}
      <text x={L} y={H - 8} fontSize="11" fill="var(--platinum-deep)">{points[0].day}</text>
      <text x={W - R} y={H - 8} textAnchor="end" fontSize="11" fill="var(--platinum-deep)">{points[points.length - 1].day}</text>
      <path d={path} fill="none" stroke="var(--accent-bright)" strokeWidth="2" vectorEffect="non-scaling-stroke" strokeLinejoin="round"/>
      {active && <>
        <line x1={x(hover!)} x2={x(hover!)} y1={T} y2={H - B} stroke="var(--platinum-deep)" strokeWidth="1" vectorEffect="non-scaling-stroke"/>
        <circle cx={x(hover!)} cy={y(active.value)} r="5" fill="var(--accent-bright)" stroke="var(--card)" strokeWidth="2"/>
      </>}
    </svg>
    {active && <figcaption className="af-tip">{active.day}: <b>{active.value.toLocaleString()}</b> {label.toLowerCase()}</figcaption>}
  </figure>
}
