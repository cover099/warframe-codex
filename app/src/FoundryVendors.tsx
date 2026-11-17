import { useEffect, useMemo, useState } from 'react'
import { getVendorPlan, type CurrencyPlan, type VendorCurrency, type VendorsView } from './backend'

function currencyName(currency: VendorCurrency) {
  return currency.kind === 'credits' ? 'Credits' : currency.name
}

const amount = (value: number) => value.toLocaleString()

/**
 * What the items you have neither built nor mastered would cost from vendors, per currency:
 * syndicate standing, item currencies, and credits at the Market or a dojo lab.
 */
export function FoundryVendors({ onOpenItem }: { onOpenItem: (path: string) => void }) {
  const [data, setData] = useState<VendorsView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [selected, setSelected] = useState<string | null>(null)
  useEffect(() => {
    let active = true
    Promise.resolve()
      .then(() => getVendorPlan())
      .then(next => { if (active) setData(next) })
      .catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [])

  const key = (plan: CurrencyPlan) => JSON.stringify(plan.currency)
  const chosen = useMemo(() => data?.currencies.find(plan => key(plan) === selected) ?? null, [data, selected])

  if (error) return <p className="error-banner" role="alert">Vendors could not be read: {error}</p>
  if (!data) return <p className="prose">Loading vendors…</p>
  if (!data.ready) return <p className="prose">Vendor data is not downloaded yet. It downloads once a week while online.</p>

  return <div className="register">
    <p className="book-note">Parts and gear you have neither built nor mastered, priced at every vendor that sells them. Something sold in two places counts under both.</p>
    <div className={chosen ? 'riven-layout open' : 'riven-layout'}>
      <ul className="resource-list" aria-label="Vendor currencies">
        {data.currencies.map(plan => {
          const short = plan.held !== null && plan.held < plan.cost
          return <li key={key(plan)}>
            <button type="button" className={selected === key(plan) ? 'resource-row vendor-row active' : 'resource-row vendor-row'} aria-pressed={selected === key(plan)} onClick={() => setSelected(current => current === key(plan) ? null : key(plan))}>
              <span className="resource-name">{currencyName(plan.currency)}<small>{plan.vendors.join(', ')}</small></span>
              <span className={short ? 'relic-figure short' : 'relic-figure'}><small>Held / to buy all</small><b>{plan.held === null ? '?' : amount(plan.held)} / {amount(plan.cost)}</b></span>
              <span className="relic-figure"><small>Frame parts</small><b>{plan.frame_parts}</b></span>
              <span className="relic-figure"><small>Weapon parts</small><b>{plan.weapon_parts}</b></span>
              <span className="relic-figure"><small>Whole</small><b>{plan.whole}</b></span>
            </button>
          </li>
        })}
      </ul>
      {chosen && <aside className="riven-detail foundry-detail" aria-label={currencyName(chosen.currency)}>
        <div className="riven-detail-head">
          <span/>
          <div>
            <h2>{currencyName(chosen.currency)}</h2>
            <dl className="riven-facts">
              <div><dt>Held</dt><dd>{chosen.held === null ? 'unknown' : amount(chosen.held)}</dd></div>
              <div><dt>To buy all</dt><dd>{amount(chosen.cost)}</dd></div>
              {chosen.credits > 0 && <div><dt>Plus credits</dt><dd>{amount(chosen.credits)}</dd></div>}
            </dl>
          </div>
          <button type="button" className="riven-close" aria-label="Close vendor details" onClick={() => setSelected(null)}>×</button>
        </div>
        <ul className="resource-needs">
          {chosen.purchases
            .slice()
            .sort((a, b) => a.cost - b.cost || a.item.localeCompare(b.item))
            .map((purchase, index) => <li key={`${purchase.item_path}-${purchase.part ?? ''}-${index}`} className={chosen.held !== null && chosen.held >= purchase.cost ? 'enough' : 'short'}>
              <button type="button" onClick={() => onOpenItem(purchase.item_path)}>
                <span>
                  {purchase.item}{purchase.part ? ` ${purchase.part}` : ''}{purchase.count > 1 ? ` ×${purchase.count}` : ''}
                  <small className="vendor-meta"> {purchase.vendor}{purchase.rank !== null ? `, rank ${purchase.rank}` : ''}{purchase.rotating ? ', rotating stock' : ''}</small>
                </span>
                <b>{amount(purchase.cost)}</b>
              </button>
            </li>)}
        </ul>
        {chosen.currency.kind === 'credits' && <p className="book-note">Credit blueprints come from the Market or a dojo lab; the item's how-to-get says which.</p>}
      </aside>}
    </div>
  </div>
}
