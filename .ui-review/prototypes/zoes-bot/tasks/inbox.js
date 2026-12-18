import { states } from './data.js'
import { ago, detail, navigation, symbol, icon, escapeText } from './ui.js'

export function inbox(view) {
  const { rows, task } = view
  const groups = Object.entries(states).map(([state, [title]]) => {
    const group = rows.filter(t => t.state === state)
    if (!group.length) return ''
    return `<h3>${symbol(state)}${title} <small>${group.length}</small></h3>
      ${group.map(t => `<button class="mail" data-select="${t.id}" aria-pressed="${task === t}">
        <strong>${escapeText(t.title)}</strong><time>${ago(t.age)}</time>
        <span class="preview">${escapeText(t.update)}</span>
      </button>`).join('')}`
  }).join('')
  return `<aside data-scroll="tasks">${groups}</aside>
    ${detail(view, `<button class="btn ghost back-to-list" data-back>${icon('arrow-left')} Tasks</button>${navigation(view)}`)}`
}
