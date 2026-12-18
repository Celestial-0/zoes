package proto

import (
	"maps"
	"slices"
	"strings"
)

// CapBotTasks gates a bot's task inbox: bot.tasks.list, bot.task.detail, bot.task.activity, bot.task.comments,
// bot.task.comment and the bot.tasks.changed push.
const CapBotTasks = "bot.tasks.v1"

// The inbox groups of a bot's task, in the order a client shows them.
const (
	TaskNeeds   = "needs"
	TaskWorking = "working"
	TaskTodo    = "todo"
	TaskDone    = "done"
	TaskFailed  = "failed"
	TaskStopped = "stopped"
)

var TaskGroups = []string{TaskNeeds, TaskWorking, TaskTodo, TaskDone, TaskFailed, TaskStopped}

// The kinds of TaskEvent.
const (
	EventCreated    = "created"
	EventQueued     = "queued"
	EventStarted    = "started"
	EventStep       = "step"
	EventTool       = "tool"
	EventQuestion   = "question"
	EventPermission = "permission"
	EventAnswer     = "answer"
	EventComment    = "comment"
	EventDone       = "done"
	EventFailed     = "failed"
	EventStopped    = "stopped"
)

// The sections bot.tasks.changed names.
const (
	SectionList     = "list"
	SectionDetail   = "detail"
	SectionActivity = "activity"
	SectionComments = "comments"
)

// The authors of a TaskComment.
const (
	AuthorOwner = "owner"
	AuthorBot   = "bot"
)

const (
	// MaxTaskComment bounds a task comment's text, in bytes.
	MaxTaskComment = 8000
	// MaxTaskPage bounds a page of tasks, events or comments; DefaultTaskPage is a page's size when the client names none.
	MaxTaskPage     = 100
	DefaultTaskPage = 50
)

var taskVerbs = map[string]verbDecoder{
	"bot.tasks.list": func(f fields, m *ClientMessage) bool {
		return botRef(f, m) && f.optionalString("group", &m.TaskGroup) && (m.TaskGroup == "" || slices.Contains(TaskGroups, m.TaskGroup)) &&
			taskPage(f, m) && f.optionalBool("countOnly", &m.CountOnly) && f.optionalBool("unwatch", &m.UnwatchTasks)
	},
	"bot.task.detail":   workerRef,
	"bot.task.activity": func(f fields, m *ClientMessage) bool { return workerRef(f, m) && taskPage(f, m) },
	"bot.task.comments": func(f fields, m *ClientMessage) bool { return workerRef(f, m) && taskPage(f, m) },
	"bot.task.comment": func(f fields, m *ClientMessage) bool {
		return workerRef(f, m) && f.text("commentId", &m.CommentID) && ValidLocalID(m.CommentID) &&
			f.get("text", &m.Text) && ValidTaskComment(m.Text)
	},
}

// TaskVerbs are the bot.tasks.v1 client verbs, sorted.
func TaskVerbs() []string {
	return slices.Sorted(maps.Keys(taskVerbs))
}

func taskVerb(f fields, m *ClientMessage) (handled, ok bool) {
	decode, handled := taskVerbs[m.Type]
	return handled, handled && decode(f, m)
}

func taskPage(f fields, m *ClientMessage) bool {
	return f.optionalString("cursor", &m.TaskCursor) && len(m.TaskCursor) <= 512 && f.optionalInt("limit", &m.PageLimit, 1, MaxTaskPage)
}

// ValidTaskComment is text a task comment may hold: not blank, at most MaxTaskComment bytes.
func ValidTaskComment(text string) bool {
	return strings.TrimSpace(text) != "" && len(text) <= MaxTaskComment
}

// TaskCounts is how many of a bot's tasks are in each group.
type TaskCounts struct {
	Needs   int `json:"needs"`
	Working int `json:"working"`
	Todo    int `json:"todo"`
	Done    int `json:"done"`
	Failed  int `json:"failed"`
	Stopped int `json:"stopped"`
}

// Add counts one more task in group.
func (c *TaskCounts) Add(group string) {
	switch group {
	case TaskNeeds:
		c.Needs++
	case TaskWorking:
		c.Working++
	case TaskTodo:
		c.Todo++
	case TaskDone:
		c.Done++
	case TaskFailed:
		c.Failed++
	case TaskStopped:
		c.Stopped++
	}
}

// TaskRow is a task in a bot's inbox. Preview is what its row says under the title: the question, the summary, the
// step under way. UpdatedAt is when it settled.
type TaskRow struct {
	TaskID    string `json:"taskId"`
	Title     string `json:"title"`
	Group     string `json:"group"`
	CreatedAt int64  `json:"createdAt"`
	Preview   string `json:"preview"`
	UpdatedAt int64  `json:"updatedAt,omitempty"`
	Agent     string `json:"agent,omitempty"`
	Branch    string `json:"branch,omitempty"`
}

// BotTasks answers bot.tasks.list: the counts of every group, a page of rows (none for countOnly) and, when more
// follow, the cursor of the next page.
type BotTasks struct {
	Type   string     `json:"type"`
	ID     string     `json:"id"`
	BotID  string     `json:"botId"`
	Counts TaskCounts `json:"counts"`
	Rows   []TaskRow  `json:"rows"`
	Cursor string     `json:"cursor,omitempty"`
}

func NewBotTasks(id, botID string, counts TaskCounts, rows []TaskRow, cursor string) BotTasks {
	return BotTasks{"bot.tasks.list", id, botID, counts, orEmpty(rows), cursor}
}

// BotTaskDetail answers bot.task.detail: the task as Chat shows it, its brief, every step of its worker's task list,
// and how many comments it has.
type BotTaskDetail struct {
	Type         string     `json:"type"`
	ID           string     `json:"id"`
	BotID        string     `json:"botId"`
	TaskID       string     `json:"taskId"`
	Delegation   Delegation `json:"delegation"`
	Brief        string     `json:"brief"`
	Steps        []WorkStep `json:"steps"`
	CommentCount int        `json:"commentCount"`
}

func NewBotTaskDetail(id, botID string, d Delegation, brief string, steps []WorkStep, comments int) BotTaskDetail {
	return BotTaskDetail{"bot.task.detail", id, botID, d.TaskID, d, brief, orEmpty(steps), comments}
}

// TaskEvent is one thing in a task's activity. Time is unix ms. RequestID is a question's or permission's, as
// permission.resolve answers it.
type TaskEvent struct {
	ID        string `json:"id"`
	Time      int64  `json:"time"`
	Kind      string `json:"kind"`
	Title     string `json:"title"`
	Text      string `json:"text,omitempty"`
	File      string `json:"file,omitempty"`
	Result    string `json:"result,omitempty"`
	RequestID string `json:"requestId,omitempty"`
}

// BotTaskActivity answers bot.task.activity: a page of the task's events, newest first.
type BotTaskActivity struct {
	Type   string      `json:"type"`
	ID     string      `json:"id"`
	BotID  string      `json:"botId"`
	TaskID string      `json:"taskId"`
	Events []TaskEvent `json:"events"`
	Cursor string      `json:"cursor,omitempty"`
}

func NewBotTaskActivity(id, botID, taskID string, events []TaskEvent, cursor string) BotTaskActivity {
	return BotTaskActivity{"bot.task.activity", id, botID, taskID, orEmpty(events), cursor}
}

// TaskComment is a comment on a task, by its owner or by the bot (AuthorID is then the bot's id). CreatedAt is unix ms.
type TaskComment struct {
	ID         string `json:"id"`
	AuthorKind string `json:"authorKind"`
	AuthorID   string `json:"authorId"`
	Text       string `json:"text"`
	CreatedAt  int64  `json:"createdAt"`
}

// BotTaskComments answers bot.task.comments: a page of the task's comments, newest first.
type BotTaskComments struct {
	Type     string        `json:"type"`
	ID       string        `json:"id"`
	BotID    string        `json:"botId"`
	TaskID   string        `json:"taskId"`
	Comments []TaskComment `json:"comments"`
	Cursor   string        `json:"cursor,omitempty"`
}

func NewBotTaskComments(id, botID, taskID string, comments []TaskComment, cursor string) BotTaskComments {
	return BotTaskComments{"bot.task.comments", id, botID, taskID, orEmpty(comments), cursor}
}

// BotTaskComment answers bot.task.comment with the comment as saved; sent again with the same commentId and text,
// it is the one saved the first time.
type BotTaskComment struct {
	Type    string      `json:"type"`
	ID      string      `json:"id"`
	BotID   string      `json:"botId"`
	TaskID  string      `json:"taskId"`
	Comment TaskComment `json:"comment"`
}

func NewBotTaskComment(id, botID, taskID string, c TaskComment) BotTaskComment {
	return BotTaskComment{"bot.task.comment", id, botID, taskID, c}
}

// BotTasksChanged tells a client watching bot BotID's tasks to read again what it shows of them: of task TaskID, or
// with TaskID "" of any. Sections, when set, are the parts that changed.
type BotTasksChanged struct {
	Type     string   `json:"type"`
	BotID    string   `json:"botId"`
	TaskID   string   `json:"taskId"`
	Sections []string `json:"sections,omitempty"`
}

func NewBotTasksChanged(botID, taskID string, sections []string) BotTasksChanged {
	return BotTasksChanged{"bot.tasks.changed", botID, taskID, sections}
}
