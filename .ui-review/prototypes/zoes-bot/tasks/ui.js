import { ICONS } from '../icons.js'
import { states } from './data.js'

export function icon(name, size = 16) {
  const [attrs, body] = ICONS[name]
  return `<svg width="${size}" height="${size}" ${attrs} aria-hidden="true">${body}</svg>`
}

export const ago = minutes => minutes ? `${minutes}m` : 'Now'
export const mark = t => `<span class="pixels color${t.color}" aria-hidden="true">${'<i></i>'.repeat(9)}</span>`
export function symbol(state) {
  const id = state === 'all' ? 'Checklist' : states[state][1]
  return `<svg class="task-symbol ${state}" width="16" height="16" fill="currentColor" aria-hidden="true"><use href="./tasks/linear-status.svg#${id}"/></svg>`
}

function tag(state) {
  return `<span class="tag task-status ${state}">${symbol(state)}${states[state][0]}</span>`
}

export const escapeText = value => value.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')

export function taskMenu(filter, workers) {
  return ['all', ...Object.keys(states)].flatMap(key => {
    const count = workers.filter(w => key === 'all' || w.status === key).length
    if (key === 'stopped' && !count) return []
    const name = key === 'all' ? 'All tasks' : states[key][0]
    return [{ lead: symbol(key), label: `${name} · ${count}`, act: 'task-filter', data: { v: key }, tick: key === filter }]
  })
}

export function navigation({ rows, task }) {
  const i = rows.indexOf(task)
  return `<div class="paging">
    <button class="ib" aria-label="Previous task" data-select="${rows[i-1]?.id}" ${i === 0 ? 'disabled' : ''}>${icon('chevron-up')}</button>
    <button class="ib" aria-label="Next task" data-select="${rows[i+1]?.id}" ${i === rows.length - 1 ? 'disabled' : ''}>${icon('chevron-down')}</button>
  </div>`
}

function choices(t) {
  return `<div class="choices">${t.choices.map((choice, i) => `<button class="btn ${i ? 'secondary' : 'primary'}" data-answer="${i}">${escapeText(choice)}</button>`).join('')}</div>`
}

function overview(t) {
  const ask = t.state === 'needs'
  const prompt = ask ? `<div class="decision">
    ${t.avatar(44)}<div><h3>${escapeText(t.question)}</h3><p>${t.context || ''}</p>
    ${choices(t)}</div>
  </div>` : ''
  return `<div class="brief"><p>${escapeText(t.summary)}</p>${prompt}
    ${t.answer && t.state === 'working' ? `<p class="answered">${icon('check')} You chose “${escapeText(t.answer)}”. ${escapeText(t.worker)} resumed.</p>` : ''}
    ${t.state === 'todo' ? `<p class="queued">${icon('clock')} ${escapeText(t.update)}</p>` : ''}
    </div>
    <details class="checklist" open>
    <summary>Progress <small>${t.completed} of ${t.steps.length}</small>${icon('chevron-right', 13)}</summary>
    ${t.steps.map((step, i) => {
      const state = i < t.completed ? 'done' : i === t.completed ? t.state : 'todo'
      return `<div class="milestone ${state}">${symbol(state)}${escapeText(step)}</div>`
    }).join('')}</details>`
}

function activity(t) {
  return t.activity.slice().reverse().map(({ time, title, glyph, state, text, file, result }, i) => {
    const pending = state === 'needs' && t.state === 'needs'
    const marker = state && state === t.state ? symbol(state) : icon(glyph ?? (state === 'needs' ? 'status-asked' : 'agent-done'))
    const open = i === 0 || pending || (i === 1 && t.state === 'needs' && file)
    return `<details class="log-entry" ${open ? 'open' : ''}>
      <summary><span class="node">${marker}</span>
        <span>${escapeText(title)}</span><time>${ago(time)}</time>${icon('chevron-right', 13)}
      </summary>
      <div class="log-detail">
        <p>${escapeText(text)}</p>
        ${file || result ? `<div class="evidence">
          ${file ? `<code>${icon('file', 14)}${escapeText(file)}</code>` : ''}
          ${result ? `<span>${icon('check', 14)}${escapeText(result)}</span>` : ''}
        </div>` : ''}
        ${pending ? choices(t) : ''}
      </div>
    </details>`
  }).join('')
}

function comments(t) {
  if (!t.comments.length) return '<div class="empty">No comments yet</div>'
  return t.comments.map(([time, author, message]) =>
    `<div class="remark">${author === 'You' ? '<span class="initial">MN</span>' : t.avatar(32)}
      <div><strong>${author === 'You' ? author : t.bot}</strong> <time>${ago(time)}</time><p>${escapeText(message)}</p></div></div>`
  ).join('')
}

export function detail({ task: t, tab }, toolbar = '') {
  const panels = { Overview: overview, Activity: activity, Comments: comments }
  return `<article class="detail">
    <div class="detail-top">
      <div class="byline">${mark(t)}${escapeText(t.worker)}<span>·</span>${icon('branch', 14)}<span class="branch-name">${escapeText(t.branch)}</span></div>
      ${toolbar}
    </div>
    <div class="task-title"><h1>${escapeText(t.title)}</h1>${tag(t.state)}</div>
    <nav aria-label="Task details" class="tabs">${Object.keys(panels).map(name =>
      `<button data-tab="${name}" class="${name === tab ? 'on' : ''}" aria-pressed="${name === tab}">${name}
      ${name === 'Comments' ? `<small>${t.comments.length}</small>` : ''}</button>`
    ).join('')}</nav>
    <section class="selectable content ${tab}">${panels[tab](t)}</section>
    <form class="reply-box">
      <span class="initial">MN</span>
      <textarea aria-label="Add a comment" placeholder="Add a comment…" rows="1">${escapeText(t.draft)}</textarea>
      <button class="btn primary" aria-label="Send comment" ${t.draft.trim() ? '' : 'disabled'}>${icon('arrow-up', 17)}</button>
    </form>
  </article>`
}
