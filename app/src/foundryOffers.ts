import type { VendorOffer } from './backend'

/** Format one vendor/syndicate/Market/Dojo offer concisely for Foundry and Farming views. */
export function formatOfferCost(offer: VendorOffer): string {
  const unit = offer.currency.kind === 'credits'
    ? 'credits'
    : offer.currency.kind === 'standing'
      ? 'standing'
      : offer.currency.name
  const parts = [`${offer.cost.toLocaleString()} ${unit}`]
  if (offer.credits > 0 && offer.currency.kind !== 'credits') {
    parts.push(`${offer.credits.toLocaleString()} credits`)
  }
  const meta: string[] = []
  if (offer.rank !== null) meta.push(`rank ${offer.rank}`)
  if (offer.rotating) meta.push('rotating')
  return meta.length ? `${parts.join(' + ')} (${meta.join(', ')})` : parts.join(' + ')
}

export function formatOfferLine(offer: VendorOffer): string {
  return `${offer.vendor}: ${formatOfferCost(offer)}`
}
