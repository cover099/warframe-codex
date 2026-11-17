import { useEffect, useState } from 'react'
import { planRivenRolls, rivenPlanOptions, setOverlayGoal, setRivenWatch, type PlanOptions, type Riven, type RivenPlan } from './backend'

/** Choose the stats you want on a riven and get the cycling steps, locks and splices to get there. */
export function RivenPlanner({ riven }: { riven: Riven }) {
  const [options, setOptions] = useState<PlanOptions | null>(null)
  const [positives, setPositives] = useState<2 | 3>(3)
  const [negative, setNegative] = useState(true)
  const [targets, setTargets] = useState<string[]>([])
  const [plan, setPlan] = useState<RivenPlan | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [following, setFollowing] = useState(false)
  async function follow(on: boolean) {
    try {
      await setOverlayGoal(riven.id, on ? targets : [], negative)
      if (on) await setRivenWatch(true)
      setFollowing(on)
    } catch (reason) {
      setError(String(reason))
    }
  }

  useEffect(() => {
    let active = true
    Promise.resolve()
      .then(() => rivenPlanOptions(riven.id))
      .then(next => { if (active) setOptions(next) })
      .catch(reason => { if (active) setError(String(reason)) })
    return () => { active = false }
  }, [riven.id])

  useEffect(() => {
    if (targets.length !== positives) { setPlan(null); return }
    let active = true
    setError(null)
    Promise.resolve()
      .then(() => planRivenRolls(riven.id, targets, negative))
      .then(next => { if (active) setPlan(next) })
      .catch(reason => { if (active) { setPlan(null); setError(String(reason)) } })
    return () => { active = false }
  }, [riven.id, targets, negative, positives])

  const splicedChosen = targets.some(tag => options?.spliced.some(choice => choice.tag === tag))
  function toggle(tag: string, spliced: boolean) {
    setTargets(current => {
      if (current.includes(tag)) return current.filter(other => other !== tag)
      if (current.length >= positives) return current
      if (spliced && splicedChosen) return current
      return [...current, tag]
    })
  }
  const cycles = (value: number) => Number.isFinite(value) ? `≈${Math.max(1, Math.round(value))}` : 'never'

  if (!options) return error ? <p className="book-note">Planner unavailable: {error}</p> : null
  return <section className="riven-planner" aria-label="Plan rolls">
    <h3>Plan rolls</h3>
    <div className="riven-level">
      <div className="tally" role="group" aria-label="Positives">
        {([2, 3] as const).map(count => <button type="button" key={count} aria-pressed={positives === count} onClick={() => { setPositives(count); setTargets(current => current.slice(0, count)) }}>{count} positives</button>)}
      </div>
      <div className="tally" role="group" aria-label="Negative">
        <button type="button" aria-pressed={negative} onClick={() => setNegative(true)}>With a negative</button>
        <button type="button" aria-pressed={!negative} onClick={() => setNegative(false)}>No negative</button>
      </div>
    </div>
    <p className="book-note">Pick {positives} stats you want ({targets.length}/{positives}). At most one spliced stat.</p>
    <div className="planner-chips" role="group" aria-label="Stats that can roll">
      {options.rollable.map(choice => <button type="button" key={choice.tag} aria-pressed={targets.includes(choice.tag)} onClick={() => toggle(choice.tag, false)}>{choice.label}</button>)}
    </div>
    <div className="planner-chips spliced" role="group" aria-label="Spliced stats">
      {options.spliced.map(choice => <button type="button" key={choice.tag} aria-pressed={targets.includes(choice.tag)} title={choice.recipe ?? undefined} onClick={() => toggle(choice.tag, true)}>
        {choice.label} <small>{choice.recipe}</small>
      </button>)}
    </div>
    {error && <p className="riven-sell-error">{error}</p>}
    {plan && <>
      <ol className="planner-steps">
        {plan.steps.map((step, index) => <li key={index} className={step.cycles ? 'cycle' : 'act'}>
          <span>{step.action}</span>
          {step.cycles > 0 && <small>{cycles(step.cycles)} cycles · {step.kuva.toLocaleString()} Kuva{step.locked ? ' (locked: double)' : ''}</small>}
        </li>)}
      </ol>
      <p className="planner-total">
        In all: about <b>{cycles(plan.cycles)}</b> cycles and <b>{plan.kuva.toLocaleString()}</b> Kuva{plan.splicer ? ', plus one Riven Splicer' : ''}.
      </p>
      <div className="planner-overlay">
        <button type="button" className="stamp" onClick={() => { void follow(!following) }}>{following ? 'Stop overlay guide' : 'Show in overlay'}</button>
        <p className="book-note">{following
          ? 'The overlay now says what to keep and do after every roll on the cycle screen.'
          : 'Guides you live on the cycle screen: keep old or new, then the next lock, splice or roll.'}</p>
      </div>
      <p className="book-note">Expected values: real runs vary a lot either way. Layout odds are taken as an even split; costs start from this riven's {riven.rerolls} rolls so far.</p>
    </>}
  </section>
}
