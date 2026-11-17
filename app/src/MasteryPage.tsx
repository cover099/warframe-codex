import { useEffect, useMemo, useState } from 'react'
import { getFoundry, getMasteryProgress, type AppView, type FoundryEntry, type FoundryTab, type ItemCategory, type MasteryProgressView } from './backend'
import { IntrinsicsPanel, StarChartPanel } from './MasteryExtras'

/** What the Foundry should show when Mastery sends the player there. `nonce` makes a repeat apply. */
export interface FoundryFocus { nonce: number; tab?: FoundryTab | 'all'; mastered?: 'any' | 'yes' | 'no'; search?: string; select?: string; sort?: string }

type Section = 'wins' | 'star-chart' | 'intrinsics'
type Wins = 'easy' | 'relics' | 'platinum'

const categoryName: Record<ItemCategory, string> = {
  frame: 'Frame', weapon: 'Weapon', companion: 'Companion', prime_part: 'Prime Parts', relic: 'Relic',
  resource: 'Resource', blueprint: 'Blueprint', vehicle: 'Vehicle', mod: 'Mod', arcane: 'Arcane',
}
const categoryTab: Partial<Record<ItemCategory, FoundryTab>> = { frame: 'warframe', companion: 'companion', vehicle: 'archwing' }

/** Mastery needed to reach a rank: 2,500 x rank squared to 30, then 147,500 per Legendary rank. */
function xpForRank(rank: number) {
  return rank <= 30 ? 2500 * rank * rank : 2_250_000 + 147_500 * (rank - 30)
}

const xp = (value: number) => Math.round(value).toLocaleString()

/** XP an item still has to give: what is left on a levelled item, everything on an unlevelled one. */
function xpLeft(item: FoundryEntry) {
  return item.mastered ? 0 : (item.max_rank - (item.rank ?? 0)) * item.xp_per_rank
}

export default function MasteryPage({ view, onOpenFoundry }: { view: AppView; onOpenFoundry: (focus: Omit<FoundryFocus, 'nonce'>) => void }) {
  const [section, setSection] = useState<Section>('wins')
  const [wins, setWins] = useState<Wins>('easy')
  const [progress, setProgress] = useState<MasteryProgressView | null>(null)
  const [items, setItems] = useState<FoundryEntry[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  // Read again after every sync: the tab may have been opened before the first one landed.
  const syncedAt = view.collection.snapshot?.observed_at
  useEffect(() => {
    let active = true
    Promise.resolve()
      .then(() => Promise.all([getMasteryProgress(), getFoundry()]))
      .then(([nextProgress, foundry]) => {
        if (!active) return
        if (nextProgress) setProgress(nextProgress)
        if (foundry) setItems(foundry.items)
        setError(null)
      })
      .catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [syncedAt])

  const { available, totals } = view.mastery
  const mastered = totals.reduce((sum, entry) => sum + entry.mastered, 0)
  const total = totals.reduce((sum, entry) => sum + entry.total, 0)

  const estimate = useMemo(() => {
    if (!items || !progress?.synced_unix) return null
    const equipment = items.reduce((sum, item) => sum + (item.mastered ? item.max_rank : item.rank ?? 0) * item.xp_per_rank, 0)
    const chart = progress.star_chart ? progress.star_chart.xp + progress.star_chart.steel_xp : 0
    const intrinsics = progress.intrinsics?.xp ?? 0
    const heldLeft = items.filter(item => item.owned).reduce((sum, item) => sum + xpLeft(item), 0)
    return { total: equipment + chart + intrinsics, heldLeft }
  }, [items, progress])
  const rank = progress?.mastery_rank ?? null
  const toNext = rank !== null && estimate ? xpForRank(rank + 1) - estimate.total : null

  return <section className="page" aria-labelledby="mastery-title">
    <div className="mark-head">
      <h1 id="mastery-title" className="mark">Mastery</h1>
      <p className="prose">Your account's progress, and the quickest ways to more: gear to level, things to build, parts to buy. Every item lives in the Foundry.</p>
    </div>

    {error && <p className="error-banner" role="alert">Mastery progress could not be read: {error}</p>}

    {!available
      ? <EmptyState title="Mastery needs an inventory read under Full access" detail="Refresh the inventory once under Full access. Companion and Overlay show the saved snapshot only."/>
      : <>
        <div className="assay-band">
          <Band summary="rank" value={rank === null ? '–' : `MR ${rank}`} label="Mastery rank" note={toNext !== null && toNext > 0 ? `About ${xp(toNext)} XP to MR ${rank! + 1}` : undefined}/>
          <Band summary="mastered" value={String(mastered)} label="Mastered" note={total ? `${Math.round(mastered / total * 100)}% of ${total} masterable items` : 'No masterable items'}/>
          {estimate && <Band summary="xp" value={xp(estimate.total)} label="Mastery XP" note="Estimate: equipment, star chart and intrinsics"/>}
          {estimate && <Band summary="held-left" value={xp(estimate.heldLeft)} label="XP left on held gear" note="Mastery still to earn from what you own"/>}
        </div>

        <div className="shield-strip" role="group" aria-label="Mastery categories">
          {totals.map(entry => <button
            type="button"
            key={entry.category}
            className="shield"
            aria-label={`${categoryName[entry.category]} ${entry.mastered}/${entry.total}`}
            title="Open the unmastered ones in the Foundry"
            onClick={() => onOpenFoundry({ tab: categoryTab[entry.category] ?? 'all', mastered: 'no', sort: 'closest' })}
          ><span className="shield-face"><b aria-hidden="true">{entry.mastered}/{entry.total}</b>{categoryName[entry.category]}</span></button>)}
        </div>

        <div className="tally mastery-sections" role="group" aria-label="Mastery section">
          {([['wins', 'Quick wins'], ['star-chart', 'Star chart'], ['intrinsics', 'Intrinsics']] as const).map(([value, label]) => <button
            type="button"
            key={value}
            aria-pressed={section === value}
            onClick={() => setSection(value)}
          >{label}</button>)}
        </div>

        {section === 'wins'
          ? <QuickWins items={items} progress={progress} wins={wins} onWins={setWins} onOpen={onOpenFoundry}/>
          : !progress?.synced_unix
            ? <EmptyState title="Progress is read on the next inventory sync" detail="Refresh the inventory once under Full access with Warframe running. The star chart and intrinsics are kept from then on."/>
            : section === 'star-chart'
              ? <StarChartPanel chart={progress.star_chart} error={progress.star_chart_error}/>
              : progress.intrinsics && <IntrinsicsPanel intrinsics={progress.intrinsics}/>}
      </>}
  </section>
}

interface Win { key: string; name: string; detail: string; value: string; path?: string }

function QuickWins({ items, progress, wins, onWins, onOpen }: {
  items: FoundryEntry[] | null
  progress: MasteryProgressView | null
  wins: Wins
  onWins: (wins: Wins) => void
  onOpen: (focus: Omit<FoundryFocus, 'nonce'>) => void
}) {
  const lists = useMemo(() => {
    const unmastered = (items ?? []).filter(item => !item.mastered)
    // Nothing to get: level what you hold, build what you can, finish intrinsics and the Steel Path.
    const easy: Win[] = [
      ...unmastered
        .filter(item => item.owned && xpLeft(item) > 0)
        .map(item => ({ key: item.path, path: item.path, name: item.name, detail: `Level it: rank ${item.rank ?? 0}/${item.max_rank}`, value: `${xp(xpLeft(item))} XP`, xp: xpLeft(item) })),
      ...unmastered
        .filter(item => !item.owned && item.ready)
        .map(item => ({ key: item.path, path: item.path, name: item.name, detail: 'Build it: every part and resource held', value: `${xp(xpLeft(item))} XP`, xp: xpLeft(item) })),
      ...(progress?.intrinsics && progress.intrinsics.max_xp > progress.intrinsics.xp
        ? [{ key: 'intrinsics', name: 'Intrinsics', detail: 'Railjack and Drifter ranks', value: `${xp(progress.intrinsics.max_xp - progress.intrinsics.xp)} XP`, xp: progress.intrinsics.max_xp - progress.intrinsics.xp }]
        : []),
      ...(progress?.star_chart && progress.star_chart.max_xp > progress.star_chart.steel_xp
        ? [{ key: 'steel', name: 'Steel Path', detail: `${progress.star_chart.total - progress.star_chart.steel_done} nodes and junctions left`, value: `${xp(progress.star_chart.max_xp - progress.star_chart.steel_xp)} XP`, xp: progress.star_chart.max_xp - progress.star_chart.steel_xp }]
        : []),
    ].sort((a, b) => b.xp - a.xp)
    const relics: Win[] = unmastered
      .filter(item => item.relic_odds !== null && item.missing_parts > 0)
      .sort((a, b) => (b.relic_odds ?? 0) - (a.relic_odds ?? 0))
      .map(item => ({ key: item.path, path: item.path, name: item.name, detail: `${item.missing_parts} part${item.missing_parts === 1 ? '' : 's'} from relics you hold`, value: `${Math.round((item.relic_odds ?? 0) * 100)}%` }))
    const platinum: Win[] = unmastered
      .filter(item => item.plat_to_finish !== null && item.missing_parts > 0)
      .sort((a, b) => (a.plat_to_finish ?? 0) - (b.plat_to_finish ?? 0))
      .map(item => ({ key: item.path, path: item.path, name: item.name, detail: `Buy ${item.missing_parts} missing part${item.missing_parts === 1 ? '' : 's'}${item.missing_resources ? `, then ${item.missing_resources} resource${item.missing_resources === 1 ? '' : 's'}` : ''}`, value: `${item.plat_to_finish}p` }))
    return { easy, relics, platinum }
  }, [items, progress])

  const notes: Record<Wins, string> = {
    easy: 'Mastery you can earn with what you already have. Biggest first.',
    relics: 'Items your relics can finish: the chance they drop every missing part, opened at the refinement you hold. Likeliest first.',
    platinum: 'Items you can finish by buying the missing parts on warframe.market, at what they sold for. Cheapest first.',
  }
  const shown = lists[wins]

  return <div className="register">
    <div className="tally" role="group" aria-label="Quick wins">
      {([['easy', 'Easy'], ['relics', 'From relics'], ['platinum', 'With platinum']] as const).map(([value, label]) => <button
        type="button"
        key={value}
        aria-pressed={wins === value}
        onClick={() => onWins(value)}
      >{label} <small>{lists[value].length}</small></button>)}
    </div>
    <p className="book-note">{notes[wins]}</p>
    {!items
      ? <p className="prose">Loading…</p>
      : shown.length
        ? <ul className="wins-list" aria-label="Quick wins list">
          {shown.slice(0, 40).map(win => <li key={win.key}>
            <button type="button" disabled={!win.path} onClick={() => win.path && onOpen({ search: win.name, select: win.path, mastered: 'any', tab: 'all' })}>
              <span className="win-name">{win.name}</span>
              <span className="win-detail">{win.detail}</span>
              <b>{win.value}</b>
            </button>
          </li>)}
        </ul>
        : <p className="prose">Nothing here right now.</p>}
  </div>
}

function Band({ summary, value, label, note }: { summary: string; value: string; label: string; note?: string }) {
  return <div className={`band-cell ${summary}`} data-summary={summary}>
    <span className="band-figure">{value}</span>
    <span className="band-label">{label}</span>
    {note && <p className="band-note">{note}</p>}
  </div>
}

function EmptyState({ title, detail }: { title: string; detail: string }) {
  return <div className="empty-state">
    <span className="void-mark" aria-hidden="true"/>
    <h2>{title}</h2>
    <p>{detail}</p>
  </div>
}
