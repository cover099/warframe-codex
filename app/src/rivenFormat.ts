import type { RivenStat } from './backend'

/** The stat at `rank`, from its rank-8 value. */
export function valueAt(value: number, rank: number, max: number) {
  return value * (rank + 1) / (max + 1)
}

export function formatStat(stat: RivenStat, value: number) {
  if (!stat.known) return '?'
  if (stat.format === 'multiplier') return `x${(1 + value).toFixed(2)}`
  const sign = value >= 0 ? '+' : ''
  if (stat.format === 'percent') return `${sign}${(value * 100).toFixed(1)}%`
  return `${sign}${value.toFixed(1)}`
}

export function gradeClass(grade: string) {
  const letter = grade[0]
  return letter === 'S' || letter === 'A' ? 'grade-a' : letter === 'B' ? 'grade-b' : letter === 'C' ? 'grade-c' : 'grade-f'
}
