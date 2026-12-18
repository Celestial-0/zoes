export const states = {
  needs: ['Needs you', 'IssueStatusTriage'],
  working: ['Working', 'IssueStatusStarted'],
  todo: ['To do', 'IssueStatusTodo'],
  done: ['Done', 'IssueStatusDone'],
  stopped: ['Stopped', 'StatusCanceled'],
}

export const tasks = [
  {
    title: 'Add Google sign-in', branch: 'feat/google-auth', state: 'needs', age: 2,
    summary: 'Add Google as a sign-in option alongside email. Link existing accounts by verified email so people keep their workspaces.',
    steps: ['Connect the Google OAuth provider', 'Match verified email addresses', 'Choose who can sign in', 'Apply the policy and run sign-in tests'],
    history: [
      { text: 'Registered the Google callback and added a Google button beside email sign-in.', file: 'auth/providers/google.ts', result: 'Callback verified' },
      { text: 'Linked existing accounts only when Google verified the email. Unverified addresses stay separate.', file: 'auth/link-account.ts', result: '6 tests passed' },
    ],
    progress: 'Checking the selected access policy against team and external accounts on staging.',
    question: 'Who should be able to sign in?',
    context: 'The staging app accepts any Google account. I can limit access to the team while we test.',
    choices: ['Only @zoes.app', 'Any Google account'],
    note: 'Keep email sign-in available for existing users.',
  },
  {
    title: 'Migrate workspace settings', branch: 'feat/settings-sync', state: 'needs', age: 8,
    summary: 'Sync shortcuts and notification settings between the desktop app and the web.',
    steps: ['Compare local and synced settings', 'Resolve conflicting shortcuts', 'Verify the migration on a fresh install'],
    history: [{ text: 'Notification preferences match. Search, Quick Open and New Task have different shortcuts on this Mac.', file: 'settings/shortcuts.json' }],
    progress: 'Importing the selected shortcuts into a clean profile and checking each binding.',
    question: 'Which shortcuts should I keep?',
    context: 'Three local shortcuts differ from the cloud copy. The local set was edited more recently.',
    choices: ['Keep local', 'Use cloud copy'],
    note: 'Leave appearance settings on each device.',
  },
  {
    title: 'Fix duplicate notifications', branch: 'fix/duplicate-alerts', state: 'working', age: 1,
    summary: 'Prevent the same alert from appearing twice when a laptop reconnects after sleep.',
    steps: ['Reproduce the reconnect issue', 'Discard repeated event IDs', 'Run reconnect tests', 'Check alerts on a second device'],
    history: [
      { text: 'Both windows replayed the same alert when the laptop woke from sleep.' },
      { text: 'Added a shared record of recently delivered event IDs across windows.', file: 'notifications/delivery.ts' },
    ],
    progress: 'Replaying the same event after reconnecting both windows. Only one alert should appear.',
    note: 'Test with two windows open.',
  },
  {
    title: 'Speed up project search', branch: 'perf/search', state: 'working', age: 4,
    summary: 'Keep search responsive in large workspaces by updating the index only for changed files.',
    steps: ['Measure search latency', 'Update the file index', 'Compare timings on 10,000 files'],
    history: [{ text: 'A cold search took 1.8 seconds across 10,000 files. Editing one file triggered a full rebuild.' }],
    progress: 'Reusing unchanged entries and indexing only files modified since the previous search.',
    note: 'Include cold starts in the benchmark.',
  },
  {
    title: 'Review the desktop update', branch: 'review/updater', state: 'working', age: 6,
    summary: 'Check the update flow for interrupted downloads and restarts with unsaved drafts.',
    steps: ['Inspect the release manifest', 'Simulate interrupted downloads', 'Check draft recovery'],
    history: [{ text: 'Compared the release hashes with the signed desktop builds.', file: 'latest.json', result: 'All hashes match' }],
    progress: 'Disconnecting halfway through an update to check whether the download resumes safely.',
    note: 'Pay special attention to offline users.',
  },
  {
    title: 'Test keyboard navigation', branch: 'qa/keyboard', state: 'todo', age: 14,
    summary: 'Walk through setup without a mouse and report any controls that cannot be reached.',
    steps: ['Check tab order', 'Verify focus after closing dialogs', 'Summarize issues'],
    note: 'Start with the new workspace dialog.',
  },
  {
    title: 'Draft release notes', branch: 'docs/release', state: 'todo', age: 18,
    summary: 'Prepare the public changelog for the next desktop release using merged changes.',
    steps: ['Collect merged changes', 'Write user-facing highlights', 'Check links'],
    note: 'Lead with the new account switcher.',
  },
  {
    title: 'Restore unsent drafts', branch: 'fix/draft-recovery', state: 'done', age: 32,
    summary: 'Drafts now survive a restart. All 12 recovery tests passed, including switching accounts before quitting.',
    steps: ['Save drafts per account', 'Restore the last draft', 'Pass all 12 recovery tests'],
    history: [
      { text: 'Keyed drafts by account and conversation to keep workspaces separate.', file: 'drafts/store.ts' },
      { text: 'Restored unsent text when reopening a conversation after a restart.', file: 'drafts/restore.ts' },
      { text: 'Covered restarts, account changes and reopening a draft in a second window.', file: 'drafts/recovery.test.ts', result: '12 tests passed' },
    ],
    note: 'Please cover account switching too.',
  },
  {
    title: 'Update onboarding copy', branch: 'docs/onboarding', state: 'done', age: 50,
    summary: 'Shortened the setup guide to three steps and verified the labels against the desktop app.',
    steps: ['Review setup labels', 'Simplify the guide', 'Check both themes'],
    history: [
      { text: 'Found two outdated button names in the workspace setup guide.' },
      { text: 'Combined the account and workspace instructions and updated both button names.', file: 'docs/onboarding.md' },
      { text: 'Checked labels and screenshots in light and dark mode.', result: 'Both themes verified' },
    ],
    note: 'Use the same labels as the app.',
  },
]

tasks.forEach((task, index) => {
  task.id = index
  task.worker = `Worker ${12 - index}`
  task.completed = task.history?.length ?? 0
  task.update = task.question ?? task.steps[task.completed] ?? task.summary
  if (task.state === 'todo') task.update = 'Waiting for a free worker slot'
  const minutes = task.age + 4 * (task.completed + 1)
  const queued = task.state === 'todo'
  task.activity = [
    { time: minutes, title: 'Zoes Bot created the task', glyph: 'bot', text: task.note },
    queued
      ? { time: minutes - 1, title: 'Added to the queue', glyph: 'clock', text: task.summary }
      : { time: minutes - 1, title: `${task.worker} started on ${task.branch}`, glyph: 'branch', text: `First step: ${task.steps[0]}.` },
    ...(task.history ?? []).map((entry, i) => ({ time: minutes - 4 * (i + 1), title: task.steps[i], ...entry })),
    { time: task.age, title: task.state === 'done' ? 'Task completed' : task.update, state: task.state,
      text: queued ? `When a slot opens, ${task.worker} will start with “${task.steps[0]}”.` : task.context ?? task.progress ?? task.summary },
  ]
  task.comments = [[minutes, 'You', task.note]]
  if (task.question) task.comments.push([minutes - 1, 'Zoes Bot', task.context])
  if (task.state !== 'todo') task.comments.push([task.age, 'Zoes Bot', task.update])
  task.draft = ''
})
