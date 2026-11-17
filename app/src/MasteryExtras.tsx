import { useState } from 'react'
import type { IntrinsicsView, StarChartView } from './backend'

const MAX_INTRINSIC = 10

/** Railjack nodes have no proper names in either data source; number them by planet instead. */
function nodeName(name: string, planet: string, index: number) {
  return /Crew Battle Node|RJMission/.test(name) ? `${planet} node ${index + 1}` : name
}

export function StarChartPanel({ chart, error }: { chart: StarChartView | null; error: string | null }) {
  const [onlyMissing, setOnlyMissing] = useState(true)
  if (!chart) return <p className="prose">{error ? `Star chart unavailable: ${error}` : 'Star chart unavailable.'}</p>
  const planets = onlyMissing ? chart.planets.filter(planet => planet.missing.length) : chart.planets
  return <div className="register">
    <div className="assay-band">
      <Stat value={`${chart.done}/${chart.total}`} label="Star chart" note={`${chart.total - chart.done} nodes left`}/>
      <Stat value={`${chart.steel_done}/${chart.steel_total}`} label="Steel Path" note={`${chart.steel_total - chart.steel_done} nodes left`}/>
    </div>
    <div className="register-controls">
      <div className="tally" role="group" aria-label="Planets shown">
        <button type="button" aria-pressed={onlyMissing} onClick={() => setOnlyMissing(true)}>With nodes left</button>
        <button type="button" aria-pressed={!onlyMissing} onClick={() => setOnlyMissing(false)}>All planets</button>
      </div>
    </div>
    <p className="book-note">Counts only: the game's per-node mastery values are not published reliably, so no XP is shown for the star chart.</p>
    {planets.length
      ? <ul className="planet-list">
        {planets.map(planet => <li key={planet.planet} className="planet">
          <div className="planet-head">
            <b>{planet.planet}</b>
            <span>{planet.done}/{planet.total}</span>
            <span className="planet-steel">{planet.steel_total ? `Steel ${planet.steel_done}/${planet.steel_total}` : 'No Steel Path'}</span>
          </div>
          {planet.missing.length > 0 && <ul className="node-list">
            {planet.missing.map((node, index) => <li key={`${node.name}-${index}`}>
              <span>{nodeName(node.name, planet.planet, index)}{node.junction && <small> junction</small>}</span>
              {node.normal && <em className="node-normal">Not done</em>}
              {node.steel_path && <em className="node-steel">Steel Path</em>}
            </li>)}
          </ul>}
        </li>)}
      </ul>
      : <p className="prose">Every node is done, normal and Steel Path.</p>}
  </div>
}

export function IntrinsicsPanel({ intrinsics }: { intrinsics: IntrinsicsView }) {
  const group = (title: string, skills: IntrinsicsView['railjack']) => <div className="intrinsic-group">
    <h3>{title}</h3>
    <ul>
      {skills.map(skill => <li key={skill.name}>
        <span>{skill.name}</span>
        <span className="intrinsic-bar"><span style={{ width: `${skill.rank / MAX_INTRINSIC * 100}%` }}/></span>
        <b className={skill.rank >= MAX_INTRINSIC ? 'maxed' : undefined}>{skill.rank}/{MAX_INTRINSIC}</b>
      </li>)}
    </ul>
  </div>
  return <div className="register">
    <div className="assay-band">
      <Stat value={intrinsics.xp.toLocaleString()} label="Intrinsics XP" note={`of ${intrinsics.max_xp.toLocaleString()}, 1,500 per rank`}/>
      <Stat value={(intrinsics.max_xp - intrinsics.xp).toLocaleString()} label="XP left"/>
    </div>
    <div className="intrinsic-groups">
      {group('Railjack', intrinsics.railjack)}
      {group('Drifter', intrinsics.drifter)}
    </div>
  </div>
}

function Stat({ value, label, note }: { value: string; label: string; note?: string }) {
  return <div className="band-cell">
    <span className="band-figure">{value}</span>
    <span className="band-label">{label}</span>
    {note && <p className="band-note">{note}</p>}
  </div>
}
