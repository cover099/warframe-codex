import { useEffect, useState } from 'react'

const KEY = 'tennoscope.farmList'

function read(): string[] {
  try { return JSON.parse(localStorage.getItem(KEY) ?? '[]') as string[] } catch { return [] }
}

/** The items starred to farm, by path, kept in step across every page that shows them. */
export function useFarmList(): [string[], (path: string) => void] {
  const [list, setList] = useState(read)
  useEffect(() => {
    const sync = () => setList(read())
    window.addEventListener('farm-list', sync)
    return () => window.removeEventListener('farm-list', sync)
  }, [])
  const toggle = (path: string) => {
    const current = read()
    const next = current.includes(path) ? current.filter(entry => entry !== path) : [...current, path]
    try { localStorage.setItem(KEY, JSON.stringify(next)) } catch { /* not remembered */ }
    window.dispatchEvent(new Event('farm-list'))
  }
  return [list, toggle]
}
