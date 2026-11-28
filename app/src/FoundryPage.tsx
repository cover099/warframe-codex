import { useEffect, useMemo, useState } from 'react'
import { writeText } from '@tauri-apps/plugin-clipboard-manager'
import { openUrl } from '@tauri-apps/plugin-opener'
import { FoundryVendors } from './FoundryVendors'
import type { FoundryFocus } from './MasteryPage'
import { useFarmList } from './farmList'
import { formatOfferCost } from './foundryOffers'
import { getFoundry, getFoundrySources, getPartSellers, getWikiGuide, type PartSellers, type ComponentSourcesView, type FoundryEntry, type GuidePoint, type Ingredient, type PartRecipeStatus, type WikiGuideView, type ComponentStatus, type FoundryItem, type FoundryTab, type FoundryView } from './backend'

const IMAGE_BASE = 'https://raw.githubusercontent.com/WFCD/warframe-items/master/data/img/'
const PAGE_SIZE = 60
const tabs: Array<[FoundryTab | 'all', string]> = [
  ['all', 'All'], ['warframe', 'Warframes'], ['primary', 'Primary'], ['secondary', 'Secondary'],
  ['melee', 'Melee'], ['companion', 'Companions'], ['archwing', 'Archwing'], ['other', 'Other'],
]
type Tri = 'any' | 'yes' | 'no'
type Kind = 'any' | 'prime' | 'normal'
type Build = 'any' | 'ready' | 'missing' | 'uncraftable'
type Sort = 'name' | 'closest' | 'most-left' | 'cheapest' | 'relics'
const sortOptions: Array<[Sort, string]> = [
  ['name', 'Name'], ['closest', 'Closest to done'], ['most-left', 'Most XP left'], ['cheapest', 'Cheapest to finish'], ['relics', 'Relic odds'],
]

/** Mastery an item still has to give. */
const xpLeft = (item: FoundryItem) => item.mastered ? 0 : (item.max_rank - (item.rank ?? 0)) * item.xp_per_rank

/** Items the sort has nothing to say about go last, in name order. */
function bySort(sort: Sort) {
  const value = (item: FoundryEntry): number | null => {
    switch (sort) {
      case 'closest': return !item.mastered && item.rank !== null ? xpLeft(item) : null
      case 'most-left': return item.mastered ? null : -xpLeft(item)
      case 'cheapest': return !item.mastered && item.missing_parts > 0 ? item.plat_to_finish : null
      case 'relics': return !item.mastered && item.relic_odds !== null ? -item.relic_odds : null
      default: return 0
    }
  }
  return (a: FoundryEntry, b: FoundryEntry) => {
    const left = value(a)
    const right = value(b)
    if (left === null || right === null) return left === right ? a.name.localeCompare(b.name) : left === null ? 1 : -1
    return left - right || a.name.localeCompare(b.name)
  }
}

const matches = (filter: Tri, value: boolean) => filter === 'any' || (filter === 'yes') === value

export default function FoundryPage({ focus }: { focus?: FoundryFocus | null }) {
  const [farm, toggleFarm] = useFarmList()
  const [data, setData] = useState<FoundryView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [tab, setTab] = useState<FoundryTab | 'all'>('warframe')
  const [search, setSearch] = useState('')
  const [kind, setKind] = useState<Kind>('any')
  const [owned, setOwned] = useState<Tri>('any')
  const [mastered, setMastered] = useState<Tri>('any')
  const [vaulted, setVaulted] = useState<Tri>('any')
  const [build, setBuild] = useState<Build>('any')
  const [shown, setShown] = useState(PAGE_SIZE)
  const [selected, setSelected] = useState<string | null>(null)
  const [sort, setSort] = useState<Sort>('name')
  const [view, setView] = useState<'items' | 'vendors'>('items')

  // Sent here from Mastery: open on what it pointed at.
  useEffect(() => {
    if (!focus) return
    setTab(focus.tab ?? 'all')
    setMastered(focus.mastered ?? 'any')
    setSearch(focus.search ?? '')
    setSort((focus.sort as Sort | undefined) ?? 'name')
    setOwned('any')
    setVaulted('any')
    setKind('any')
    setBuild('any')
    setSelected(focus.select ?? null)
    setView('items')
  }, [focus])

  useEffect(() => {
    let active = true
    getFoundry()
      .then(next => { if (active) setData(next) })
      .catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [])

  const visible = useMemo(() => {
    const needle = search.trim().toLowerCase()
    return (data?.items ?? [])
      .filter(item => tab === 'all' || item.tab === tab)
      .filter(item => kind === 'any' || (kind === 'prime') === item.prime)
      .filter(item => matches(owned, item.owned) && matches(mastered, item.mastered) && matches(vaulted, item.vaulted))
      .filter(item => build === 'any'
        || (build === 'ready' && item.ready)
        || (build === 'missing' && item.craftable && !item.ready)
        || (build === 'uncraftable' && !item.craftable))
      .filter(item => !needle || item.name.toLowerCase().includes(needle)
        || item.components.some(component => `${item.name} ${component.name}`.toLowerCase().includes(needle)))
      .sort(bySort(sort))
  }, [data, tab, search, kind, owned, mastered, vaulted, build, sort])
  useEffect(() => setShown(PAGE_SIZE), [tab, search, kind, owned, mastered, vaulted, build, sort])

  const chosen = data?.items.find(item => item.path === selected) ?? null

  return <section className="page" aria-labelledby="foundry-title">
    <div className="mark-head">
      <h1 id="foundry-title" className="mark">Foundry</h1>
      <p className="prose">Every Warframe, weapon and companion: what it takes to build, what you hold, what is missing and where to get it.</p>
    </div>

    {error && <p className="error-banner" role="alert">{error}</p>}

    {!data
      ? !error && <p className="prose">Loading the foundry…</p>
      : !data.catalog_ready
        ? <Empty title="The item catalog is not downloaded yet" detail="Refresh the inventory once while online."/>
        : <>
        <div className="tally foundry-views" role="group" aria-label="Foundry view">
          <button type="button" aria-pressed={view === 'items'} onClick={() => setView('items')}>Items</button>
          <button type="button" aria-pressed={view === 'vendors'} onClick={() => setView('vendors')}>Vendors</button>
        </div>
        {view === 'vendors'
          ? <FoundryVendors onOpenItem={path => { setView('items'); setSelected(path) }}/>
          : <div className="register">
          <div className="tally foundry-tabs" role="group" aria-label="Category">
            {tabs.map(([value, label]) => <button type="button" key={value} aria-pressed={tab === value} onClick={() => setTab(value)}>{label}</button>)}
          </div>
          <div className="register-controls">
            <label className="search-slot">
              <svg className="punch-glyph" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="square"><circle cx="10.5" cy="10.5" r="7"/><path d="M15.5 15.5 22 22"/></svg>
              <span className="sr-only">Search the foundry</span>
              <input type="search" aria-label="Search the foundry" placeholder="Search items or parts…" value={search} onChange={event => setSearch(event.target.value)}/>
            </label>
          </div>
          <div className="foundry-filters">
            <Choice label="Type" value={kind} options={[['any', 'Any'], ['prime', 'Prime'], ['normal', 'Normal']]} onChange={setKind}/>
            <Choice label="Owned" value={owned} options={triOptions} onChange={setOwned}/>
            <Choice label="Mastered" value={mastered} options={triOptions} onChange={setMastered}/>
            <Choice label="Vaulted" value={vaulted} options={triOptions} onChange={setVaulted}/>
            <Choice label="Sort" value={sort} options={sortOptions} onChange={setSort}/>
            <Choice label="Build" value={build} options={[['any', 'Any'], ['ready', 'Ready'], ['missing', 'Missing parts'], ['uncraftable', 'Not crafted']]} onChange={setBuild}/>
          </div>
          <div className="register-bar">
            <span className="register-line">
              {visible.length} items{!data.holdings_known && ' · read the inventory once to see what you hold'}
            </span>
          </div>

          <div className={chosen ? 'riven-layout open' : 'riven-layout'}>
            {visible.length
              ? <div>
                <ul className="foundry-grid" aria-label="Foundry items">
                  {visible.slice(0, shown).map(item => <li key={item.path} className="foundry-cell">
                    <FoundryCard item={item} active={item.path === selected} onSelect={() => setSelected(current => current === item.path ? null : item.path)}/>
                    {!item.mastered && <button type="button" className="af-star foundry-star" aria-pressed={farm.includes(item.path)} aria-label={`${farm.includes(item.path) ? 'Remove' : 'Add'} ${item.name} ${farm.includes(item.path) ? 'from' : 'to'} the farming list`} title="Farming list" onClick={() => toggleFarm(item.path)}>{farm.includes(item.path) ? '★' : '☆'}</button>}
                  </li>)}
                </ul>
                {shown < visible.length && <button type="button" className="stamp foundry-more" onClick={() => setShown(count => count + PAGE_SIZE)}>Show more ({visible.length - shown} left)</button>}
              </div>
              : <Empty title="Nothing matches" detail="Try another search or filter."/>}
            {chosen && <FoundryDetail key={chosen.path} item={chosen} onClose={() => setSelected(null)}/>}
          </div>
        </div>}
        </>}
  </section>
}

const triOptions: Array<[Tri, string]> = [['any', 'Any'], ['yes', 'Yes'], ['no', 'No']]

function Choice<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: Array<[T, string]>; onChange: (value: T) => void }) {
  return <div className="sort-slot" role="group" aria-label={label}>
    <span>{label}</span>
    <div className="tally">
      {options.map(([option, text]) => <button type="button" key={option} aria-pressed={value === option} onClick={() => onChange(option)}>{text}</button>)}
    </div>
  </div>
}

function status(item: FoundryItem) {
  if (!item.craftable) return <span className="foundry-missing">Not crafted: see how to get</span>
  if (item.ready) return <span className="foundry-ready">Ready to build</span>
  const parts = item.missing_parts ? `${item.missing_parts} part${item.missing_parts === 1 ? '' : 's'}` : ''
  const resources = item.missing_resources ? `${item.missing_resources} resource${item.missing_resources === 1 ? '' : 's'}` : ''
  return <span className="foundry-missing">Missing {[parts, resources].filter(Boolean).join(' · ')}</span>
}

function FoundryCard({ item, active, onSelect }: { item: FoundryEntry; active: boolean; onSelect: () => void }) {
  const [artFailed, setArtFailed] = useState(false)
  return <button type="button" className={active ? 'foundry-card active' : 'foundry-card'} aria-pressed={active} onClick={onSelect}>
    <span className="foundry-name">{item.name}</span>
    <span className="foundry-top">
      <span className="foundry-art">{item.image_name && !artFailed && <img src={IMAGE_BASE + item.image_name} alt="" loading="lazy" onError={() => setArtFailed(true)}/>}</span>
      <PartIcons item={item}/>
    </span>
    <span className="foundry-badges">
      {item.mastered && <em className="badge-mastered">Mastered</em>}
      {item.owned && <em className="badge-owned">Owned</em>}
      {item.vaulted && <em className="badge-vaulted">Vaulted</em>}
    </span>
    {!item.mastered && item.rank !== null && <span className="foundry-level">Rank {item.rank}/{item.max_rank} · {xpLeft(item).toLocaleString()} XP left</span>}
    {status(item)}
    {!item.mastered && item.missing_parts > 0 && item.plat_to_finish !== null && <span className="foundry-plat">{item.plat_to_finish}p to finish</span>}
    {!item.mastered && item.relic_odds !== null && <span className="foundry-plat">{Math.round(item.relic_odds * 100)}% from your relics</span>}
  </button>
}

/** The blueprint and parts as small icons: lit when you hold enough, dim when missing. */
function PartIcons({ item }: { item: FoundryEntry }) {
  const parts = item.components.filter(component => component.role !== 'resource')
  if (parts.length === 0) return null
  return <span className="part-icons" aria-label={`${parts.filter(part => part.held >= part.needed).length} of ${parts.length} parts held`}>
    {parts.slice(0, 8).map(part => {
      const enough = part.held >= part.needed
      return <span key={part.path} className={enough ? 'part-icon held' : 'part-icon'} title={`${part.name}: ${part.held}/${part.needed}${enough ? '' : ' (missing)'}`}>
        {part.image_name ? <img src={IMAGE_BASE + part.image_name} alt="" loading="lazy"/> : <span>{part.name.slice(0, 2)}</span>}
        {part.needed > 1 && <em>{part.held}/{part.needed}</em>}
      </span>
    })}
  </span>
}

function roleLabel(component: ComponentStatus) {
  return component.role === 'blueprint' ? 'Blueprint' : component.role === 'part' ? 'Part' : component.role === 'item' ? 'Item' : 'Resource'
}

function FoundryDetail({ item, onClose }: { item: FoundryEntry; onClose: () => void }) {
  const [sources, setSources] = useState<ComponentSourcesView[] | null>(null)
  const [sourceError, setSourceError] = useState<string | null>(null)
  const [open, setOpen] = useState<string | null>(item.components.find(component => component.role !== 'resource' && component.held < component.needed)?.path ?? null)
  useEffect(() => {
    let active = true
    getFoundrySources(item.path)
      .then(next => { if (active) setSources(next) })
      .catch(reason => { if (active) setSourceError(String(reason)) })
    return () => { active = false }
  }, [item.path])
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape') onClose() }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [onClose])

  return <aside className="riven-detail foundry-detail" aria-label={item.name}>
    <div className="riven-detail-head">
      {item.image_name ? <img src={IMAGE_BASE + item.image_name} alt=""/> : <span/>}
      <div>
        <h2>{item.name}</h2>
        <dl className="riven-facts">
          <div><dt>MR</dt><dd>{item.mastery_req}</dd></div>
          {item.rank !== null && <div><dt>Rank</dt><dd>{item.rank}/{item.max_rank}</dd></div>}
          {!item.mastered && <div><dt>XP left</dt><dd>{xpLeft(item).toLocaleString()}</dd></div>}
          {!item.mastered && item.plat_to_finish !== null && item.missing_parts > 0 && <div><dt>To finish</dt><dd>{item.plat_to_finish}p</dd></div>}
          <div><dt>Credits</dt><dd>{item.total_credits.toLocaleString()}</dd></div>
          {item.vaulted && <div><dt>Vaulted</dt><dd>Yes</dd></div>}
        </dl>
        <p className="foundry-status">{status(item)}</p>
      </div>
      <button type="button" className="riven-close" aria-label="Close item details" onClick={onClose}>×</button>
    </div>

    <WikiGuide
      title={item.name}
      heading="How to get"
      empty={item.prime && item.craftable ? 'Drops from relics: open a part below to see which ones.' : 'The wiki has no how-to-get section for this item.'}
    />

    {!item.craftable && (() => {
      const whole = sources?.find(entry => entry.path === item.path && entry.offers.length > 0)
      return whole ? <section className="foundry-totals" aria-label="Where to buy">
        <h3 className="foundry-subhead">Available from</h3>
        <ul className="foundry-offers">
          {whole.offers.map((offer, index) => <li key={`${offer.vendor}-${index}`}>
            <span>{offer.vendor}</span><b>{formatOfferCost(offer)}</b>
          </li>)}
        </ul>
      </section> : null
    })()}

    {item.craftable && <h3 className="foundry-subhead">Components</h3>}
    <ul className="foundry-components">
      {item.components.map(component => {
        const short = component.held < component.needed
        const source = sources?.find(entry => entry.path === component.path)
        const hasSources = !!source && (source.offers.length > 0 || source.relics.length > 0 || source.missions.length > 0 || source.platinum !== null)
        const expanded = open === component.path
        return <li key={component.path} className={short ? 'short' : 'have'}>
          <button type="button" className="foundry-component" aria-expanded={expanded} onClick={() => setOpen(current => current === component.path ? null : component.path)}>
            <span className="foundry-role">{roleLabel(component)}</span>
            <span className="foundry-component-name">{component.name}</span>
            <b>{component.held.toLocaleString()}/{component.needed.toLocaleString()}</b>
          </button>
          {component.recipe && <PartRecipe recipe={component.recipe} needed={component.needed} showBuilt={component.role !== 'resource'}/>}
          {expanded && <div className="foundry-sources">
            {short && component.tradable && component.role !== 'resource' && <Sellers path={component.path} missing={component.needed - component.held}/>}
            {!sources
              ? <p className="book-note">{sourceError ? `Sources unavailable: ${sourceError}` : 'Loading sources…'}</p>
              : hasSources && <Sources source={source!}/>}
            {(component.role === 'resource' || component.role === 'item') && <WikiGuide title={component.name} heading={`Getting ${component.name}`} empty="The wiki has no how-to-get section for this." compact/>}
          </div>}
        </li>
      })}
    </ul>

    {item.total_resources.length > 0 && <section className="foundry-totals" aria-label="Total resources">
      <h3 className="foundry-subhead">Total resources</h3>
      <p className="book-note">The build plus every part and crafted resource still to craft, {item.total_credits.toLocaleString()} credits in all.</p>
      <ul>{item.total_resources.map(ingredient => <IngredientRow key={ingredient.path} ingredient={ingredient}/>)}</ul>
    </section>}
  </aside>
}

function Sources({ source }: { source: ComponentSourcesView }) {
  const [allRelics, setAllRelics] = useState(false)
  const relics = allRelics ? source.relics : source.relics.slice(0, 6)
  return <>
    {source.offers.length > 0 && <ul className="foundry-offers" aria-label="Vendors">
      {source.offers.map((offer, index) => <li key={`${offer.vendor}-${index}`}>
        <span>{offer.vendor}</span><b>{formatOfferCost(offer)}</b>
      </li>)}
    </ul>}
    {source.platinum !== null && <p className="foundry-price">Sold for about <b>{source.platinum}p</b> on warframe.market</p>}
    {source.relics.length > 0 && <table className="foundry-relics">
      <thead><tr><th scope="col">Relic</th><th scope="col">Intact</th><th scope="col">Radiant</th><th scope="col">You have</th></tr></thead>
      <tbody>
        {relics.map(relic => <tr key={relic.relic} className={relic.held ? 'held' : undefined}>
          <th scope="row">{relic.relic}{relic.vaulted === true && <small> vaulted</small>}</th>
          <td>{relic.chances[0] ? `${relic.chances[0]}%` : '–'}</td>
          <td>{relic.chances[3] ? `${relic.chances[3]}%` : '–'}</td>
          <td>{relic.held || '–'}</td>
        </tr>)}
      </tbody>
    </table>}
    {source.relics.length > 6 && <button type="button" className="foundry-toggle" onClick={() => setAllRelics(value => !value)}>{allRelics ? 'Fewer relics' : `All ${source.relics.length} relics`}</button>}
    {source.missions.length > 0 && <ul className="foundry-missions">
      {source.missions.slice(0, 6).map(mission => <li key={mission.location}><span>{mission.location}</span><b>{mission.chance}%</b></li>)}
    </ul>}
  </>
}

function Empty({ title, detail }: { title: string; detail: string }) {
  return <div className="empty-state">
    <span className="void-mark" aria-hidden="true"/>
    <h2>{title}</h2>
    <p>{detail}</p>
  </div>
}

/** The wiki's own how-to-get text for a page: vendors, quests, missions and costs. */
export function WikiGuide({ title, heading, empty, compact = false }: { title: string; heading: string; empty: string; compact?: boolean }) {
  const [view, setView] = useState<WikiGuideView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [original, setOriginal] = useState(false)
  useEffect(() => {
    let active = true
    Promise.resolve()
      .then(() => getWikiGuide(title))
      .then(next => { if (active) setView(next) })
      .catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [title])
  return <section className={compact ? 'wiki-guide compact' : 'wiki-guide'} aria-label={heading}>
    <div className="wiki-guide-head">
      <h3>{heading}</h3>
      <span className="wiki-guide-links">
        {view?.points && view.guide && <span className="guide-legend" aria-hidden="true"><mark className="key-quest">quest</mark><mark className="key-vendor">vendor</mark><mark className="key-resource">resource</mark><mark className="key-place">place</mark><mark className="key-enemy">enemy</mark></span>}
        {view?.points && view.guide && <button type="button" className="foundry-toggle" onClick={() => setOriginal(value => !value)}>{original ? 'Show summary' : 'Show wiki text'}</button>}
        {view && <button type="button" className="foundry-toggle" onClick={() => { void openUrl(view.url) }}>Open on wiki</button>}
      </span>
    </div>
    {error
      ? <p className="book-note">Wiki unavailable: {error}</p>
      : !view
        ? <p className="book-note">Loading from the wiki…</p>
        : !view.guide
          ? <p className="book-note">{empty}</p>
          : original || !view.points
            ? view.guide.map((line, index) => line.kind === 'heading'
              ? <h4 key={index}>{line.text}</h4>
              : <p key={index}>{line.text}</p>)
            : <GuidePoints points={view.points}/>}
  </section>
}

/** What crafting a part, sub-item or crafted resource takes, expanding nested recipes recursively. */
function PartRecipe({ recipe, needed, showBuilt = true, nested = false }: { recipe: PartRecipeStatus; needed: number; showBuilt?: boolean; nested?: boolean }) {
  if (recipe.batches === 0 || recipe.built >= needed) {
    return showBuilt && !nested ? <p className="part-recipe built">Built</p> : null
  }
  const craftNote = recipe.yield_count > 1
    ? `Craft ${recipe.batches}× (makes ${(recipe.batches * recipe.yield_count).toLocaleString()})`
    : recipe.batches > 1
      ? `Craft ${recipe.batches}×`
      : null
  return <ul className={nested ? 'part-recipe nested' : 'part-recipe'} aria-label="Crafting takes">
    {craftNote && <li className="part-craft-note"><span>{craftNote}</span></li>}
    {recipe.ingredients.map(ingredient => <IngredientRow key={ingredient.path} ingredient={ingredient}/>)}
    {recipe.credits > 0 && <li className="part-credits"><span>Credits</span><b>{(recipe.credits * recipe.batches).toLocaleString()}</b></li>}
  </ul>
}

function IngredientRow({ ingredient }: { ingredient: Ingredient }) {
  const hasNested = !!ingredient.recipe && ingredient.recipe.batches > 0
  return <li className={`${ingredient.held >= ingredient.needed ? 'enough' : 'short'}${hasNested ? ' has-nested' : ''}`}>
    <div className="ingredient-line">
      <span>{ingredient.name}</span>
      <b>{ingredient.held.toLocaleString()}/{ingredient.needed.toLocaleString()}</b>
    </div>
    {hasNested && ingredient.recipe && <PartRecipe recipe={ingredient.recipe} needed={ingredient.needed} showBuilt={false} nested/>}
  </li>
}

/** Condensed points, with a point's details nested under it. */
function GuidePoints({ points }: { points: GuidePoint[] }) {
  return <ul className="guide-points">
    {points.map((point, index) => point.heading
      ? <li key={index} className="guide-heading">{point.text}</li>
      : <li key={index} className={point.depth ? 'guide-detail' : undefined}>
        {point.spans.length
          ? point.spans.map((span, at) => span.kind === 'text'
            ? <span key={at}>{span.text}</span>
            : <mark key={at} className={`key-${span.kind}`} title={span.kind}>{span.text}</mark>)
          : point.text}
      </li>)}
  </ul>
}

/** warframe.market's own whisper, pasted into the game's chat to message a seller. */
function whisper(user: string, item: string, platinum: number) {
  return `/w ${user} Hi! I want to buy: "${item}" for ${platinum} platinum. (warframe.market)`
}

/** Who is selling a missing part right now, with the message to send them. */
function Sellers({ path, missing }: { path: string; missing: number }) {
  const [view, setView] = useState<PartSellers | null | undefined>(undefined)
  const [error, setError] = useState<string | null>(null)
  const [copied, setCopied] = useState<string | null>(null)
  useEffect(() => {
    let active = true
    Promise.resolve()
      .then(() => getPartSellers(path))
      .then(next => { if (active) setView(next) })
      .catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [path])

  async function copy(user: string, item: string, platinum: number) {
    try {
      await writeText(whisper(user, item, platinum))
      setCopied(user)
    } catch (reason) {
      setError(`Could not copy: ${String(reason)}`)
    }
  }

  return <section className="part-sellers" aria-label="Buy now">
    <h4>Buy now{missing > 1 ? ` (you need ${missing})` : ''}</h4>
    {error
      ? <p className="book-note">{error}</p>
      : view === undefined
        ? <p className="book-note">Finding sellers…</p>
        : view === null
          ? <p className="book-note">warframe.market does not list this part.</p>
          : view.sellers.length === 0
            ? <p className="book-note">Nobody online is selling it right now.</p>
            : <>
              <ul>
                {view.sellers.slice(0, 5).map(seller => <li key={seller.user}>
                  <span className={`seller-dot ${seller.status}`} title={seller.status}/>
                  <span className="part-seller-name">{seller.user}</span>
                  <b>{seller.platinum}p</b>
                  <small>×{seller.quantity}</small>
                  <button type="button" className="foundry-toggle" onClick={() => { void copy(seller.user, view.market_name, seller.platinum) }}>
                    {copied === seller.user ? 'Copied' : 'Copy message'}
                  </button>
                </li>)}
              </ul>
              <p className="book-note">Paste the copied message into Warframe's chat to whisper the seller.</p>
            </>}
  </section>
}
