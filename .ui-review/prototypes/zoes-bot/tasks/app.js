import { states, tasks } from './data.js'
import { icon, symbol, escapeText } from './ui.js'
import { inbox } from './inbox.js'

export function seedTasks(addWorker, asks, zoe) {
  for (const task of tasks) {
    const id = `zoe-${task.id}`
    addWorker({ id, bot: zoe.id, th: zoe.id, title: task.title, agent: zoe.engine, branch: task.branch,
      steps: task.steps, p: task.completed / task.steps.length, status: task.state, speed: 0, task })
    if (task.question) asks.push({ id, worker: id, th: zoe.id, bot: zoe.id, q: task.question, opts: task.choices })
  }
  zoe.thread.push(
    { id: 'release-request', who: 'me', text: 'Get the desktop release ready. Check with me before changing sign-in or migrating settings.' },
    { id: 'release-tasks', by: zoe.id, kind: 'tasks' },
    ...asks.filter(a => a.bot === zoe.id).map(a => ({ id: a.id, kind: 'ask', by: zoe.id })),
  )
}

export function taskLink(workers, card = false) {
  const waiting = workers.filter(w => w.status === 'needs').length
  const count = waiting ? `<span class="badge waiting">${waiting}</span>` : ''
  if (!card) return `<button class="btn pill" data-act="tasks">${symbol('all')} Tasks ${count}</button>`
  return `<button class="task-link" data-act="tasks">${symbol('all')}
    <span><b>Desktop release</b><br>${workers.length} tasks · ${workers.filter(w => w.status === 'working').length} working · ${waiting} ${waiting === 1 ? 'needs' : 'need'} you</span>
    ${icon('chevron-right')}</button>`
}

function workerTask(w, ask, bot, fig) {
  w.task ??= {
    title: w.title, worker: w.agent, branch: w.branch, steps: w.steps,
    summary: `Work on ${w.branch} in ${w.project} with ${w.agent}.`,
    comments: [], activity: [{ time: 0, title: 'Worker started', glyph: 'branch', text: `${w.agent} checked out ${w.branch} in ${w.project}.` }], draft: '', age: 0,
  }
  const task = w.task
  if (ask && !task.question) {
    task.question = ask.q
    task.choices = ask.opts
    task.comments.push([0, bot.name, ask.q])
  }
  if (ask?.answer && !task.answer) {
    task.answer = ask.answer
    if (w.speed === 0) w.p = (task.completed + 1) / w.steps.length
    task.comments.push([0, 'You', task.answer])
    task.activity.push({ time: 0, title: `You chose “${task.answer}”`, glyph: 'comment', text: task.question })
  }
  task.completed = Math.floor(w.p * w.steps.length)
  if (w.status !== task.state) {
    task.state = w.status
    const next = w.steps[task.completed]
    const title = w.status === 'needs' ? ask.q : w.status === 'working' && next ? next : states[w.status][0]
    const text = w.status === 'working' && task.progress ? task.progress
      : w.status === 'needs' ? `${w.agent} paused at “${next}” and needs your decision.`
      : `${task.completed} of ${w.steps.length} steps completed on ${w.branch}.`
    task.activity.push({ time: 0, title, state: w.status, text })
    task.age = 0
  }
  task.update = w.status === 'todo' ? 'Waiting for a free worker slot' : w.status === 'needs' ? ask.q : w.status === 'stopped' ? 'Stopped' : w.steps[task.completed] || task.summary
  task.avatar = size => fig(bot, size, null, { still: true })
  task.bot = escapeText(bot.name)
  return task
}

export function taskPage(bot, workers, asks, fig) {
  const all = workers.map((w, index) => {
    const task = workerTask(w, asks.find(a => a.worker === w.id), bot, fig)
    task.id = w.id
    task.color = index % 5
    return task
  })
  const keys = Object.keys(states)
  all.sort((a, b) => keys.indexOf(a.state) - keys.indexOf(b.state))
  bot.inbox ??= { filter: 'all', tab: 'Overview' }
  const view = bot.inbox
  if (view.selected) {
    view.task = all.find(t => t.id === view.selected)
    delete view.selected
  }
  const rows = all.filter(t => view.filter === 'all' || t.state === view.filter)
  if (!rows.includes(view.task)) {
    view.task = rows[0]
    view.tab = 'Overview'
  }
  const empty = `<div class="empty">${fig(bot, 56, null, { still: true })}<b>${all.length ? 'No tasks in this group' : 'No tasks yet'}</b>
    ${all.length ? '<button class="btn secondary" data-act="task-filter" data-v="all">View all tasks</button>' : ''}</div>`
  const label = view.filter === 'all' ? 'All tasks' : states[view.filter][0]
  return `<div id="stage"><div class="inbox ${view.reading ? 'reading' : ''}">
    <header>
      <button class="identity" data-act="tab" data-v="chat" title="Back to chat">${escapeText(bot.name)}</button>
      <button class="task-filter" data-act="task-menu" aria-haspopup="menu" aria-label="Filter tasks, ${label}">
        ${view.filter === 'all' ? '' : symbol(view.filter)}${label} <small>${rows.length}</small> ${icon('chevron-down', 13)}
      </button>
    </header>
    ${rows.length ? inbox({ ...view, rows }) : empty}
  </div></div>`
}

export function bindInbox(root, current, workers, asks, answerAsk, paint) {
  function refresh() {
    paint()
    root.querySelector('.mail[aria-pressed=true]')?.scrollIntoView({block: 'nearest'})
  }
  root.addEventListener('click', e => {
    const button = e.target.closest('#stage button')
    if (!button || button.form || button.dataset.act) return
    const { select, tab, answer, back } = button.dataset
    const view = current().inbox
    if (select) Object.assign(view, { task: workers.find(w => w.id === select).task, reading: true, tab: 'Overview' })
    if (back !== undefined) view.reading = false
    if (tab) view.tab = tab
    if (answer) answerAsk(asks.find(a => a.worker === view.task.id), view.task.choices[answer])
    refresh()
  })
  root.addEventListener('input', e => {
    if (!e.target.matches('#stage textarea')) return
    current().inbox.task.draft = e.target.value
    e.target.form.querySelector('button').disabled = !e.target.value.trim()
  })
  root.addEventListener('keydown', e => {
    if (e.target.matches('#stage textarea') && e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault()
      e.target.form.requestSubmit()
    }
  })
  root.addEventListener('submit', e => {
    if (!e.target.matches('#stage form')) return
    e.preventDefault()
    const view = current().inbox
    const task = view.task
    if (!task.draft.trim()) return
    task.comments.push([0, 'You', task.draft.trim()])
    task.activity.push({ time: 0, title: 'You added a comment', glyph: 'comment', text: task.draft.trim() })
    task.draft = ''
    task.age = 0
    view.tab = 'Comments'
    root.querySelector('#stage textarea').blur()
    refresh()
    root.querySelector('#stage textarea').focus()
    const comments = root.querySelector('.Comments')
    comments.scrollTop = comments.scrollHeight
  })
}
