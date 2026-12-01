import { useEffect, useMemo, useState } from 'react'
import { getStats, type DayRecord } from './backend'

type Measure = 'platinum' | 'collection_platinum' | 'ducats' | 'collection_ducats' | 'endo' | 'credits'
type Range = '7d' | '30d' | '90d' | 'all'

const MEASURES: Array<[Measure, string]> = [
  ['platinum', 'Platinum'],
  ['collection_platinum', 'Collection plat'],
  ['ducats', 'Ducats'],
  ['collection_ducats', 'Collection ducats'],
  ['endo', 'Endo'],
  ['credits', 'Credits'],
]

const RANGES: Array<[Range, string, number | null]> = [
  ['7d', '7d', 7],
  ['30d', '30d', 30],
  ['90d', '90d', 90],
  ['all', 'All', null],
]

function sliceRange(days: DayRecord[], range: Range): DayRecord[] {
  const span = RANGES.find(([id]) => id === range)?.[2] ?? null
  if (!span || days.length === 0) return days
  const latestDay = days[days.length - 1].day
  const latestMs = Date.parse(`${latestDay}T00:00:00Z`)
  if (Number.isNaN(latestMs)) return days.slice(-span)
  const cutoff = latestMs - (span - 1) * 86_400_000
  return days.filter(record => {
    const ms = Date.parse(`${record.day}T00:00:00Z`)
    return Number.isNaN(ms) ? true : ms >= cutoff
  })
}

/** Stats: your balances and collection valuation on every day the app synced your inventory. */
export default function StatsPage() {
  const [days, setDays] = useState<DayRecord[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [measure, setMeasure] = useState<Measure>('platinum')
  const [range, setRange] = useState<Range>('all')

  useEffect(() => {
    let active = true
    Promise.resolve().then(getStats).then(next => { if (active) setDays(next) }).catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [])

  const visible = useMemo(() => (days ? sliceRange(days, range) : []), [days, range])
  const latest = visible[visible.length - 1]
  const first = visible[0]
  const change = (key: Measure) => {
    const populated = visible.filter(record => record[key] != null)
    if (populated.length < 2) return null
    const nowVal = populated[populated.length - 1][key]!
    const thenVal = populated[0][key]!
    return { delta: nowVal - thenVal, since: populated[0].day }
  }

  return <section className="page" aria-labelledby="stats-title">
    <div className="mark-head">
      <h1 id="stats-title" className="mark">Your stats</h1>
      <p className="prose">Your balances and collection market value, saved once a day whenever the app syncs your inventory.</p>
    </div>
    {error && <p className="error-banner" role="alert">{error}</p>}
    {days && days.length === 0 && <p className="prose">Nothing recorded yet. Refresh your inventory and today&apos;s balances will appear here.</p>}
    {days && days.length > 0 && <>
      <div className="tally" role="group" aria-label="Timeframe">
        {RANGES.map(([id, label]) =>
          <button type="button" key={id} aria-pressed={range === id} onClick={() => setRange(id)}>{label}</button>)}
      </div>
      <div className="af-tiles">
        <div className="af-tile"><small>Days recorded</small><b>{visible.length}</b><small>since {first?.day}</small></div>
        {latest?.mastery_rank != null && <div className="af-tile"><small>Mastery rank</small><b>{latest.mastery_rank}</b></div>}
        {MEASURES.map(([key, label]) => {
          const diff = change(key)
          return <button type="button" key={key} className={measure === key ? 'af-tile af-pick current' : 'af-tile af-pick'} aria-pressed={measure === key} onClick={() => setMeasure(key)}>
            <small>{label}</small>
            <b>{latest?.[key] == null ? '–' : latest[key]!.toLocaleString()}</b>
            <small>{diff === null ? 'Graph it' : `${diff.delta >= 0 ? '+' : ''}${diff.delta.toLocaleString()} since ${diff.since}`}</small>
          </button>
        })}
      </div>
      <BalanceChart days={visible} measure={measure} label={MEASURES.find(([key]) => key === measure)![1]}/>
      <table className="af-table">
        <thead><tr><th>Day</th><th>Platinum</th><th>Collection plat</th><th>Ducats</th><th>Collection ducats</th><th>Endo</th><th>Credits</th><th>MR</th></tr></thead>
        <tbody>
          {[...visible].reverse().map(day => <tr key={day.day}>
            <td>{day.day}</td>
            <td>{day.platinum?.toLocaleString() ?? '–'}</td>
            <td>{day.collection_platinum?.toLocaleString() ?? '–'}</td>
            <td>{day.ducats?.toLocaleString() ?? '–'}</td>
            <td>{day.collection_ducats?.toLocaleString() ?? '–'}</td>
            <td>{day.endo?.toLocaleString() ?? '–'}</td>
            <td>{day.credits?.toLocaleString() ?? '–'}</td>
            <td>{day.mastery_rank ?? '–'}</td>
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
  if (points.length < 2) return <div className="af-chart af-chart-empty"><p className="prose">{label}: the graph appears once there are two days recorded in this range.</p></div>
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
  const active = hover === null ? null : points[Math.min(hover, points.length - 1)]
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
        <line x1={x(Math.min(hover!, points.length - 1))} x2={x(Math.min(hover!, points.length - 1))} y1={T} y2={H - B} stroke="var(--platinum-deep)" strokeWidth="1" vectorEffect="non-scaling-stroke"/>
        <circle cx={x(Math.min(hover!, points.length - 1))} cy={y(active.value)} r="5" fill="var(--accent-bright)" stroke="var(--card)" strokeWidth="2"/>
      </>}
    </svg>
    {active && <figcaption className="af-tip">{active.day}: <b>{active.value.toLocaleString()}</b> {label.toLowerCase()}</figcaption>}
  </figure>
}
