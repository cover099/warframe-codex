import { useEffect, useState } from 'react'
import type { WorldReset } from './backend'

const WEEK = 7 * 86400
/** 1970-01-05T00:00Z, the first Monday after the epoch: every weekly reset lands on this grid. */
const MONDAY = 4 * 86400
const STORAGE_PREFIX = 'tennoscope.weekly.'

interface Chore {
  id: string
  label: string
  detail?: string | null
  /** Runs per week for a counted chore (Netracells); absent for a single tick. */
  max?: number
}

interface Group { title: string; chores: Chore[] }

/** The next Monday 00:00 UTC strictly after `now`. */
function nextMonday(now: number) {
  return MONDAY + (Math.floor((now - MONDAY) / WEEK) + 1) * WEEK
}

/**
 * When this week's chores run out: the live Archon hunt expiry (or Teshin's, a second before it),
 * moved on by whole weeks once it has passed so a stale fetch still rolls the list over on time.
 */
function weeklyEnds(resets: WorldReset[], now: number) {
  const live = resets.find(reset => reset.name === 'Archon hunt' && reset.ends > 0)
    ?? resets.find(reset => reset.name === "Teshin's weekly" && reset.ends > 0)
  let ends = live?.ends ?? nextMonday(now)
  if (ends <= now) ends += Math.ceil((now - ends + 1) / WEEK) * WEEK
  return ends
}

/** The reset week a boundary closes, rounded so 23:59:59 Sunday and 00:00 Monday agree. */
function weekKey(ends: number) {
  return Math.round((ends - MONDAY) / WEEK)
}

type Done = Record<string, number>

function load(week: number): Done {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(STORAGE_PREFIX + week) ?? '{}')
    if (!parsed || typeof parsed !== 'object') return {}
    return Object.fromEntries(Object.entries(parsed).filter(([, value]) => typeof value === 'number' && value > 0)) as Done
  } catch {
    return {}
  }
}

/** Keep this week's ticks and drop any earlier week's, which can never be shown again. */
function save(week: number, done: Done) {
  try {
    for (let index = localStorage.length - 1; index >= 0; index--) {
      const key = localStorage.key(index)
      if (key?.startsWith(STORAGE_PREFIX) && key !== STORAGE_PREFIX + week) localStorage.removeItem(key)
    }
    if (Object.keys(done).length) localStorage.setItem(STORAGE_PREFIX + week, JSON.stringify(done))
    else localStorage.removeItem(STORAGE_PREFIX + week)
  } catch {
    // Storage is a convenience: a private window still ticks, it just forgets on close.
  }
}

const SEARCH_PULSES = 5
const ARCHIMEDEA_COST = 2

function netracellCap(done: Done) {
  const spent = ((done['deep-archimedea'] ?? 0) > 0 ? ARCHIMEDEA_COST : 0)
    + ((done['temporal-archimedea'] ?? 0) > 0 ? ARCHIMEDEA_COST : 0)
  return Math.max(0, SEARCH_PULSES - spent)
}

function groups(resets: WorldReset[], baro: { location: string } | null, done: Done): Group[] {
  const detail = (name: string) => resets.find(reset => reset.name === name)?.detail ?? null
  return [
    {
      title: 'Missions',
      chores: [
        { id: 'archon', label: 'Archon Hunt', detail: detail('Archon hunt') },
        { id: 'deep-archimedea', label: 'Deep Archimedea', detail: '2 Search Pulses' },
        { id: 'temporal-archimedea', label: 'Temporal Archimedea', detail: '2 Search Pulses' },
        { id: 'netracells', label: 'Netracells', detail: 'Shares 5 Search Pulses with DA/TA', max: netracellCap(done) },
        { id: 'descendia-sp', label: 'Descendia (Steel Path)' },
        { id: 'descendia', label: 'Descendia (Normal)', detail: 'Optional' },
        { id: 'nightwave', label: 'Nightwave weeklies', detail: 'Weekly & Elite acts' },
        { id: 'duviri-circuit', label: 'Duviri Circuit' },
        { id: 'calendar-1999', label: '1999 Calendar' },
        { id: 'kahl', label: "Kahl's Garrison" },
        { id: 'ayatan', label: "Maroo's Ayatan Hunt" },
      ],
    },
    {
      title: 'Vendors',
      chores: [
        { id: 'teshin', label: 'Teshin: Steel Path Honors', detail: detail("Teshin's weekly") },
        { id: 'iron-wake', label: 'Iron Wake: Kuva & Rivens' },
        { id: 'bird3', label: 'Bird 3: Archon Shard' },
        { id: 'acrithis', label: 'Acrithis: Duviri wares' },
        ...baro ? [{ id: 'baro', label: "Baro Ki'Teer", detail: baro.location }] : [],
      ],
    },
  ]
}

/** "3d 4h", "5h 12m". */
function left(seconds: number) {
  const s = Math.max(0, Math.floor(seconds))
  const d = Math.floor(s / 86400)
  const h = Math.floor((s % 86400) / 3600)
  const m = Math.floor((s % 3600) / 60)
  return d ? `${d}d ${h}h` : `${h}h ${m}m`
}

interface Props {
  resets: WorldReset[]
  /** Baro, while he is visiting: his visit is a chore only then. */
  baro: { location: string } | null
  now: number
  /** Told how many chores are done, for the tab's badge. */
  onProgress?: (done: number, total: number) => void
}

/** Warframe's weekly chores, ticked off per reset week and cleared when the week rolls over. */
export default function WeeklyChecklist({ resets, baro, now, onProgress }: Props) {
  const ends = weeklyEnds(resets, now)
  const week = weekKey(ends)
  const [stored, setStored] = useState(() => ({ week, done: load(week) }))
  // A new reset week is a new list; React re-renders straight away with it.
  if (stored.week !== week) setStored({ week, done: load(week) })
  const done = stored.week === week ? stored.done : {}

  const sections = groups(resets, baro, done)
  const chores = sections.flatMap(section => section.chores)
  const complete = (chore: Chore) => (done[chore.id] ?? 0) >= (chore.max ?? 1)
  const finished = chores.filter(complete).length

  useEffect(() => { onProgress?.(finished, chores.length) }, [onProgress, finished, chores.length])

  const set = (id: string, count: number) => {
    const next = { ...done }
    if (count > 0) next[id] = count
    else delete next[id]
    // Deep & Temporal Archimedea share the 5 weekly Search Pulses with Netracells: clamp any
    // stored Netracell runs when ticking either Archimedea shrinks the remaining cap.
    const cap = netracellCap(next)
    if ((next.netracells ?? 0) > cap) {
      if (cap > 0) next.netracells = cap
      else delete next.netracells
    }
    setStored({ week, done: next })
    save(week, next)
  }
  const reset = () => { setStored({ week, done: {} }); save(week, {}) }

  return <section className="weekly" aria-label="Weekly checklist">
    <div className="weekly-top">
      <span><b>{finished}/{chores.length} done</b><small>Resets in {left(ends - now)}</small></span>
      <button type="button" className="weekly-reset" onClick={reset} disabled={!Object.keys(done).length}>Reset all</button>
    </div>
    {sections.map(section => <div key={section.title}>
      <h3 className="timers-head">{section.title}</h3>
      <ul className="weekly-list">
        {section.chores.map(chore => {
          const count = done[chore.id] ?? 0
          const max = chore.max ?? 1
          return <li key={chore.id} className={complete(chore) ? 'done' : undefined}>
            <label>
              <input type="checkbox" checked={count >= max} onChange={event => set(chore.id, event.target.checked ? max : 0)} />
              <span><b>{chore.label}</b>{chore.detail && <small>{chore.detail}</small>}</span>
            </label>
            {chore.max && <span className="weekly-count">
              <button type="button" aria-label={`${chore.label}: one fewer`} disabled={count === 0} onClick={() => set(chore.id, count - 1)}>−</button>
              <span aria-label={`${chore.label} runs`}>{count}/{max}</span>
              <button type="button" aria-label={`${chore.label}: one more`} disabled={count >= max} onClick={() => set(chore.id, count + 1)}>+</button>
            </span>}
          </li>
        })}
      </ul>
    </div>)}
  </section>
}
