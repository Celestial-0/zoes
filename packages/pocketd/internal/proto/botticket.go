package proto

// CodeBotPaused is the error code of bot.ticket.hand to a bot that is paused: a paused bot takes no turns. A ticket
// that is gone or already started is answered unknown_ticket or ticket_busy.
const CodeBotPaused = "bot_paused"
