import { useEffect, useMemo, useState } from 'react'
import { getRelics, type RelicValue, type RelicsView } from './backend'

const IMAGE_BASE = 'https://raw.githubusercontent.com/WFCD/warframe-items/master/data/img/'
const TIERS = ['Intact', 'Exceptional', 'Flawless', 'Radiant'] as const
const ERAS = ['Lith', 'Meso', 'Neo', 'Axi', 'Requiem'] as const

type SortKey = 'intact' | 'radiant' | 'radshare' | 'gain' | 'ducats' | 'held' | 'name'
const sorts: Array<{ key: SortKey; label: string; value: (relic: RelicValue) => number }> = [
  { key: 'intact', label: 'Intact run', value: relic => relic.platinum_per_run[0] },
  { key: 'radiant', label: 'Radiant run', value: relic => relic.platinum_per_run[3] },
  { key: 'radshare', label: 'Radshare', value: relic => relic.radshare },
  { key: 'gain', label: 'Refine gain', value: relic => relic.refine_gain },
  { key: 'ducats', label: 'Ducats', value: relic => relic.ducats_per_run[0] },
  { key: 'held', label: 'Held', value: relic => total(relic) },
  { key: 'name', label: 'Name', value: () => 0 },
]
type Vault = 'all' | 'available' | 'vaulted'

const total = (relic: RelicValue) => relic.held.reduce((sum, count) => sum + count, 0)
const plat = (value: number) => `${value.toFixed(1)}p`

export default function RelicsPage() {
  const [data, setData] = useState<RelicsView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [search, setSearch] = useState('')
  const [era, setEra] = useState<string>('all')
  const [vault, setVault] = useState<Vault>('all')
  const [sort, setSort] = useState<SortKey>('intact')
  const [open, setOpen] = useState<string | null>(null)

  useEffect(() => {
    let active = true
    getRelics()
      .then(next => { if (active) setData(next) })
      .catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [])

  const visible = useMemo(() => {
    const needle = search.trim().toLowerCase()
    const by = sorts.find(option => option.key === sort) ?? sorts[0]
    return (data?.relics ?? [])
      .filter(relic => era === 'all' || relic.era === era)
      .filter(relic => vault === 'all' || (vault === 'vaulted') === relic.vaulted)
      .filter(relic => !needle || relic.name.toLowerCase().includes(needle) || relic.rewards.some(reward => reward.name.toLowerCase().includes(needle)))
      .sort((a, b) => sort === 'name'
        ? a.name.localeCompare(b.name, undefined, { numeric: true })
        : by.value(b) - by.value(a) || a.name.localeCompare(b.name, undefined, { numeric: true }))
  }, [data, search, era, vault, sort])

  return <section className="page" aria-labelledby="relics-title">
    <div className="mark-head">
      <h1 id="relics-title" className="mark">Relics</h1>
      <p className="prose">Every relic held, valued to open: the average a run returns at each refinement, what refining adds, and what a radiant share returns.</p>
    </div>

    {error && <p className="error-banner" role="alert">{error}</p>}

    {!data
      ? !error && <p className="prose">Loading relics…</p>
      : !data.table_ready
        ? <Empty title="The relic table is not downloaded yet" detail="It downloads with the item catalog. Refresh the inventory once while online."/>
        : <div className="register">
          <div className="register-controls">
            <label className="search-slot">
              <svg className="punch-glyph" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="square"><circle cx="10.5" cy="10.5" r="7"/><path d="M15.5 15.5 22 22"/></svg>
              <span className="sr-only">Search relics</span>
              <input type="search" aria-label="Search relics" placeholder="Search relics or rewards…" value={search} onChange={event => setSearch(event.target.value)}/>
            </label>
            <div className="tally" role="group" aria-label="Era">
              {(['all', ...ERAS] as const).map(value => <button type="button" key={value} aria-pressed={era === value} onClick={() => setEra(value)}>{value === 'all' ? 'All' : value}</button>)}
            </div>
            <div className="tally" role="group" aria-label="Vaulted">
              {([['all', 'Any'], ['available', 'Droppable'], ['vaulted', 'Vaulted']] as const).map(([value, label]) => <button type="button" key={value} aria-pressed={vault === value} onClick={() => setVault(value)}>{label}</button>)}
            </div>
          </div>
          <div className="sort-slot" role="group" aria-label="Sort relics">
            <span>Sort</span>
            <div className="tally">
              {sorts.map(option => <button type="button" key={option.key} aria-pressed={sort === option.key} onClick={() => setSort(option.key)}>{option.label}</button>)}
            </div>
          </div>
          <div className="register-bar">
            <span className="register-line">
              {visible.length} of {data.relics.length} relics
              {data.prices_ready
                ? data.prices_date ? ` · prices are what items sold for on ${data.prices_date}` : ''
                : ' · prices not loaded yet, values read 0'}
            </span>
          </div>

          {visible.length
            ? <ul className="relic-list" aria-label="Relics">
              {visible.map(relic => <li key={relic.name}>
                <RelicRow relic={relic} open={open === relic.name} onToggle={() => setOpen(current => current === relic.name ? null : relic.name)}/>
              </li>)}
            </ul>
            : <Empty title="No relics match" detail={data.relics.length ? 'Try another search or filter.' : 'This account holds no relics.'}/>}
        </div>}
  </section>
}

function RelicRow({ relic, open, onToggle }: { relic: RelicValue; open: boolean; onToggle: () => void }) {
  const [artFailed, setArtFailed] = useState(false)
  const held = TIERS.map((tier, index) => [tier, relic.held[index]] as const).filter(([, count]) => count > 0)
  return <div className={open ? 'relic-row open' : 'relic-row'}>
    <button type="button" className="relic-summary" aria-expanded={open} onClick={onToggle}>
      <span className="relic-name">
        {relic.image_name && !artFailed && <img src={IMAGE_BASE + relic.image_name} alt="" onError={() => setArtFailed(true)}/>}
        <span>
          <b>{relic.name}</b>
          {relic.vaulted ? <em className="relic-vaulted">Vaulted</em> : <em className="relic-droppable">Droppable</em>}
          <small>{held.map(([tier, count]) => `${count} ${tier}`).join(' · ')}</small>
        </span>
      </span>
      <Figure label="Intact run" value={plat(relic.platinum_per_run[0])}/>
      <Figure label="Radiant run" value={plat(relic.platinum_per_run[3])}/>
      <Figure label="Refine gain" value={`${relic.refine_gain >= 0 ? '+' : ''}${plat(relic.refine_gain)}`} tone={relic.refine_gain >= 1 ? 'good' : undefined}/>
      <Figure label="Radshare" value={plat(relic.radshare)}/>
      <Figure label="Ducats" value={relic.ducats_per_run[0].toFixed(0)}/>
    </button>
    {open && <div className="relic-detail">
      <table>
        <thead>
          <tr><th scope="col">Reward</th><th scope="col">Plat</th><th scope="col">Ducats</th>{TIERS.map(tier => <th scope="col" key={tier}>{tier}</th>)}</tr>
        </thead>
        <tbody>
          {relic.rewards.map(reward => <tr key={reward.name} className={reward.rarity}>
            <th scope="row"><span className={`rarity-dot ${reward.rarity}`} title={reward.rarity}/>{reward.name}</th>
            <td>{reward.platinum === null ? '–' : `${reward.platinum}p`}</td>
            <td>{reward.ducats ?? '–'}</td>
            {reward.chances.map((chance, index) => <td key={TIERS[index]}>{chance ? `${chance}%` : '–'}</td>)}
          </tr>)}
        </tbody>
        <tfoot>
          <tr><th scope="row">Average per run</th><td/><td/>{relic.platinum_per_run.map((value, index) => <td key={TIERS[index]}>{plat(value)}</td>)}</tr>
        </tfoot>
      </table>
      {relic.unpriced > 0 && <p className="relic-note">{relic.unpriced} reward{relic.unpriced === 1 ? ' has' : 's have'} no market price and count as 0p.</p>}
    </div>}
  </div>
}

function Figure({ label, value, tone }: { label: string; value: string; tone?: 'good' }) {
  return <span className={tone ? `relic-figure ${tone}` : 'relic-figure'}><small>{label}</small><b>{value}</b></span>
}

function Empty({ title, detail }: { title: string; detail: string }) {
  return <div className="empty-state">
    <span className="void-mark" aria-hidden="true"/>
    <h2>{title}</h2>
    <p>{detail}</p>
  </div>
}
