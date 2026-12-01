import { useEffect, useMemo, useRef, useState } from 'react'
import type { AppView, CollectionItem, ItemCategory } from './backend'

export interface QuickSearchPage {
  id: string
  label: string
  group: string
}

export type QuickSearchSelection =
  | { kind: 'page'; page: string }
  | { kind: 'modplanner'; query: string }
  | { kind: 'foundry'; path: string; name: string }
  | { kind: 'collection'; query: string }

interface ResultRow {
  key: string
  title: string
  subtitle: string
  badge: string
  selection: QuickSearchSelection
  score: number
}

const CATEGORY_LABELS: Record<ItemCategory, string> = {
  frame: 'Warframe',
  weapon: 'Weapon',
  companion: 'Companion',
  prime_part: 'Prime Part',
  relic: 'Relic',
  resource: 'Resource',
  blueprint: 'Blueprint',
  vehicle: 'Vehicle',
  mod: 'Mod',
  arcane: 'Arcane',
}

const FOUNDRY_CATEGORIES = new Set<ItemCategory>(['frame', 'weapon', 'companion', 'vehicle'])

function matchScore(name: string, query: string): number {
  const lower = name.toLowerCase()
  if (lower === query) return 0
  if (lower.startsWith(query)) return 1
  if (lower.includes(` ${query}`)) return 2
  if (lower.includes(query)) return 3
  return -1
}

export default function QuickSearchModal({
  open,
  view,
  pages,
  onClose,
  onSelect,
}: {
  open: boolean
  view: AppView | null
  pages: QuickSearchPage[]
  onClose: () => void
  onSelect: (selection: QuickSearchSelection) => void
}) {
  const [query, setQuery] = useState('')
  const [activeIndex, setActiveIndex] = useState(0)
  const inputRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    if (!open) return
    setQuery('')
    setActiveIndex(0)
    requestAnimationFrame(() => inputRef.current?.focus())
  }, [open])

  // Deduplicate collection + unmastered checklist entries by base id so multi-rank mods/arcanes appear once.
  const searchableItems = useMemo(() => {
    if (!view) return [] as Array<{ baseId: string; item: CollectionItem; totalQty: number }>
    const map = new Map<string, { baseId: string; item: CollectionItem; totalQty: number }>()
    for (const item of [...view.collection.items, ...view.mastery.items]) {
      const baseId = item.id.split('#')[0]
      const existing = map.get(baseId)
      if (!existing) {
        map.set(baseId, { baseId, item, totalQty: item.quantity })
      } else {
        existing.totalQty += item.quantity
        if (item.mastered && !existing.item.mastered) {
          existing.item = { ...existing.item, mastered: true }
        }
        if ((item.platinum ?? 0) > (existing.item.platinum ?? 0)) {
          existing.item = { ...existing.item, platinum: item.platinum }
        }
      }
    }
    return [...map.values()]
  }, [view])

  const results = useMemo<ResultRow[]>(() => {
    const q = query.trim().toLowerCase()
    const rows: ResultRow[] = []

    for (const entry of pages) {
      if (!q) {
        rows.push({
          key: `page:${entry.id}`,
          title: entry.label,
          subtitle: entry.group,
          badge: 'Page',
          selection: { kind: 'page', page: entry.id },
          score: 0,
        })
      } else {
        const score = matchScore(`${entry.label} ${entry.group}`, q)
        if (score >= 0) {
          rows.push({
            key: `page:${entry.id}`,
            title: entry.label,
            subtitle: entry.group,
            badge: 'Page',
            selection: { kind: 'page', page: entry.id },
            score,
          })
        }
      }
    }

    if (q) {
      for (const { baseId, item, totalQty } of searchableItems) {
        const score = matchScore(item.name, q)
        if (score < 0) continue
        const parts: string[] = []
        if (totalQty > 0) parts.push(`Owned ×${totalQty}`)
        else parts.push('Not owned')
        if (item.mastered) parts.push('Mastered')
        if (item.platinum != null) parts.push(`${item.platinum}p`)

        let selection: QuickSearchSelection
        if (item.category === 'mod' || item.category === 'arcane') {
          selection = { kind: 'modplanner', query: item.name }
        } else if (FOUNDRY_CATEGORIES.has(item.category)) {
          selection = { kind: 'foundry', path: baseId, name: item.name }
        } else {
          selection = { kind: 'collection', query: item.name }
        }

        rows.push({
          key: `item:${baseId}`,
          title: item.name,
          subtitle: parts.join(' · '),
          badge: CATEGORY_LABELS[item.category],
          selection,
          score: score + 0.5,
        })
      }
    }

    rows.sort((a, b) => a.score - b.score || a.title.localeCompare(b.title))
    return rows.slice(0, 24)
  }, [pages, searchableItems, query])

  const clampedIndex = results.length ? Math.min(activeIndex, results.length - 1) : 0

  if (!open) return null

  function choose(row: ResultRow) {
    onSelect(row.selection)
    onClose()
  }

  return <div
    className="quick-search-backdrop"
    role="presentation"
    onMouseDown={event => { if (event.target === event.currentTarget) onClose() }}
  >
    <div
      className="quick-search-dialog"
      role="dialog"
      aria-modal="true"
      aria-label="Quick search"
    >
      <div className="quick-search-head">
        <input
          ref={inputRef}
          type="search"
          className="quick-search-input"
          value={query}
          onChange={event => { setQuery(event.target.value); setActiveIndex(0) }}
          onKeyDown={event => {
            if (event.key === 'Escape') {
              event.preventDefault()
              onClose()
            } else if (event.key === 'ArrowDown') {
              event.preventDefault()
              setActiveIndex(i => (results.length ? (i + 1) % results.length : 0))
            } else if (event.key === 'ArrowUp') {
              event.preventDefault()
              setActiveIndex(i => (results.length ? (i - 1 + results.length) % results.length : 0))
            } else if (event.key === 'Enter' && results[clampedIndex]) {
              event.preventDefault()
              choose(results[clampedIndex])
            }
          }}
          placeholder="Jump to a page, warframe, weapon, relic, mod, or arcane…"
          aria-label="Quick search"
        />
        <kbd className="quick-search-kbd">Esc</kbd>
      </div>
      <ul className="quick-search-list" role="listbox" aria-label="Search results">
        {results.length === 0
          ? <li className="quick-search-empty">No matching pages or items.</li>
          : results.map((row, index) => <li key={row.key} role="option" aria-selected={index === clampedIndex}>
            <button
              type="button"
              className={index === clampedIndex ? 'quick-search-row active' : 'quick-search-row'}
              onMouseEnter={() => setActiveIndex(index)}
              onClick={() => choose(row)}
            >
              <span className="quick-search-main">
                <b>{row.title}</b>
                <small>{row.subtitle}</small>
              </span>
              <span className="quick-search-badge">{row.badge}</span>
            </button>
          </li>)}
      </ul>
    </div>
  </div>
}
